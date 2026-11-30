"""Exercise the exact embedded guardian with real Linux processes (no Rust).

All signals are to test-owned children/groups. The test is also a subreaper
for abnormal guardian death; normal guardian exit must reap its descendants.
"""
import ctypes
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import sqlite3
import subprocess
import tempfile
import time
import unittest

import verify_native_run as oracle
import test_native_lifecycle_guards as lifecycle

ROOT = Path(__file__).resolve().parents[1]
GUARD = ROOT / 'crates/harness-adapters/src/native_process/guardian.py'
PYTHON = '/usr/bin/python3'
SOURCE = GUARD.read_text(encoding='utf-8')


def stat(pid):
    fields = Path(f'/proc/{pid}/stat').read_bytes().rsplit(b') ', 1)[1].split()
    return fields[0], int(fields[2]), int(fields[19])


def group_alive(group):
    for entry in Path('/proc').iterdir():
        if entry.name.isascii() and entry.name.isdigit():
            try: state, actual, _ = stat(int(entry.name))
            except FileNotFoundError: continue
            if actual == group and state not in (b'Z',b'X'):
                return True
    return False


def wait_stopped(group):
    end = time.monotonic() + 4
    while time.monotonic() < end:
        if not group_alive(group): return
        time.sleep(.01)
    raise AssertionError('owned group still running')


def launch_worker(worker, root, deadline_ms=3000, start=None, pipes=False, source=SOURCE):
    owner = os.getpid()
    argv = [PYTHON,'-I','-S','-c',source,str(owner),str(stat(owner)[2] if start is None else start),
            str(time.time_ns()//1_000_000+deadline_ms),'150',*worker]
    return subprocess.Popen(argv,cwd=root,process_group=0,env={'PATH':'/usr/bin:/bin','LANG':'C.UTF-8','LC_ALL':'C.UTF-8','HOME':'/nonexistent'},
                            stdin=subprocess.PIPE if pipes else subprocess.DEVNULL,stdout=subprocess.PIPE if pipes else subprocess.DEVNULL,
                            stderr=subprocess.PIPE if pipes else subprocess.DEVNULL)


def launch(code, root, deadline_ms=3000, start=None, args=(), pipes=False, source=SOURCE):
    return launch_worker([PYTHON, '-c', code, *args], root, deadline_ms, start, pipes, source)


def embedded_script(filename, constant):
    # Execute exactly the Python bytes compiled into the corresponding Rust
    # adapter, rather than a duplicate implementation of the fixture.
    text = (GUARD.parent.parent / filename).read_text(encoding='utf-8')
    matches = re.findall(r'const ' + re.escape(constant) + r': &str = r#"(.*?)"#;', text, re.S)
    if len(matches) != 1:
        raise AssertionError(f'expected exactly one embedded script: {constant}')
    return matches[0]


class GuardianTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # PR_SET_CHILD_SUBREAPER. A host refusing this test capability must not
        # claim orphan-cleanup test success. No controller uses ctypes.
        if ctypes.CDLL(None, use_errno=True).prctl(36,1,0,0,0) != 0:
            raise RuntimeError('test subreaper unavailable')

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(); self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.owned = []

    def tearDown(self):
        for proc in self.owned:
            # Owned exact subprocess objects; group id remains pinned while the
            # group leader has not been reaped. No signals to stored guesses.
            if proc.poll() is None:
                try: os.killpg(proc.pid,signal.SIGKILL)
                except ProcessLookupError: pass
                proc.wait(timeout=5)
        end = time.monotonic()+2
        while time.monotonic()<end:
            try:
                pid,_ = os.waitpid(-1,os.WNOHANG)
                if pid==0: time.sleep(.01)
            except ChildProcessError: break

    def test_success_preserves_literal_argv_stdin_and_exit_status(self):
        proc=launch("import sys; print(sys.argv[1]); print(sys.stdin.read()); raise SystemExit(7)",self.root,args=('literal ; $(not-shell)',),pipes=True); self.owned.append(proc)
        out,err=proc.communicate(b'input',timeout=5)
        self.assertEqual(proc.returncode,7);self.assertEqual(out,b'literal ; $(not-shell)\ninput\n');self.assertEqual(err,b'')
        wait_stopped(proc.pid)

    def test_inherited_sigchld_ignore_preserves_worker_error(self):
        source = 'import signal; signal.signal(signal.SIGCHLD, signal.SIG_IGN)\n' + SOURCE
        proc = launch('raise SystemExit(7)', self.root, source=source)
        self.owned.append(proc)
        self.assertEqual(proc.wait(timeout=4), 7)

    def wait_ready(self):
        deadline = time.monotonic() + 3
        while not (self.root / 'ready').exists():
            self.assertLess(time.monotonic(), deadline, 'worker did not reach readiness')
            time.sleep(.005)

    def test_observed_term_before_spawn_prevents_effect(self):
        # Deterministic injection at handler installation, with a real signal
        # to the test-owned guardian. No worker has been spawned yet.
        prefix = """import os,signal
original_signal=signal.signal
def hooked(sig, handler):
    result=original_signal(sig,handler)
    if sig==signal.SIGTERM and callable(handler):
        os.kill(os.getpid(),signal.SIGTERM)
    return result
signal.signal=hooked
"""
        proc = launch("open('effect','w').close()", self.root, source=prefix + SOURCE)
        self.owned.append(proc)
        self.assertEqual(proc.wait(timeout=4), 125)
        self.assertFalse((self.root / 'effect').exists())

    def test_pending_inherited_term_is_observed_before_spawn(self):
        prefix = ('import os,signal; signal.pthread_sigmask(signal.SIG_BLOCK,{signal.SIGTERM}); '
                  'os.kill(os.getpid(),signal.SIGTERM)\n')
        proc = launch("open('effect','w').close()", self.root, source=prefix + SOURCE)
        self.owned.append(proc)
        self.assertEqual(proc.wait(timeout=4), 125)
        self.assertFalse((self.root / 'effect').exists())

    def test_term_mask_is_unblocked_for_worker(self):
        prefix = 'import signal; signal.pthread_sigmask(signal.SIG_BLOCK,{signal.SIGTERM,signal.SIGCHLD})\n'
        code = ("import signal; mask=signal.pthread_sigmask(signal.SIG_BLOCK,[]); "
                "assert signal.SIGTERM not in mask and signal.SIGCHLD not in mask")
        proc = launch(code, self.root, source=prefix + SOURCE)
        self.owned.append(proc)
        self.assertEqual(proc.wait(timeout=4), 0)

    def test_term_handler_exit_zero_does_not_report_success(self):
        code = ("import signal,time,sys\nsignal.signal(signal.SIGTERM,lambda *_: sys.exit(0))\n"
                "open('ready','w').close()\nwhile True: time.sleep(.01)")
        proc = launch(code, self.root)
        self.owned.append(proc)
        self.wait_ready()
        os.killpg(proc.pid, signal.SIGTERM)
        self.assertEqual(proc.wait(timeout=4), -signal.SIGTERM)
        wait_stopped(proc.pid)

    def test_direct_term_stops_worker_with_bounded_grace(self):
        code = ("import signal,time\nsignal.signal(signal.SIGTERM,signal.SIG_IGN)\n"
                "open('ready','w').close();time.sleep(1.5);open('late','w').close()")
        proc = launch(code, self.root, deadline_ms=5000)
        self.owned.append(proc)
        self.wait_ready()
        proc.send_signal(signal.SIGTERM)
        self.assertNotEqual(proc.wait(timeout=1.2), 0)
        wait_stopped(proc.pid)
        time.sleep(1.5)
        self.assertFalse((self.root / 'late').exists())

    def test_worker_signal_exit_is_preserved_with_inherited_mask(self):
        prefix = 'import signal; signal.pthread_sigmask(signal.SIG_BLOCK,{signal.SIGUSR1})\n'
        code = ('import os,signal; signal.pthread_sigmask(signal.SIG_UNBLOCK,{signal.SIGUSR1}); '
                'os.kill(os.getpid(),signal.SIGUSR1)')
        proc = launch(code, self.root, source=prefix + SOURCE)
        self.owned.append(proc)
        self.assertEqual(proc.wait(timeout=4), -signal.SIGUSR1)

    def test_guardian_reaps_orphan_after_worker_exit(self):
        code = "import os,time,pathlib\nif os.fork()==0:\n pathlib.Path('child').write_text(str(os.getpid()));time.sleep(30)\nelse:\n while not pathlib.Path('child').exists(): time.sleep(.005)"
        proc = launch(code, self.root)
        self.owned.append(proc)
        self.assertEqual(proc.wait(timeout=4), 0)
        child = int((self.root / 'child').read_text())
        self.assertFalse(Path(f'/proc/{child}').exists(), 'guardian did not reap its descendant')

    def test_subreaper_refusal_prevents_spawn(self):
        # Inject a failing system-call wrapper; not a real host denial.
        prefix = "import ctypes\nclass Denied:\n def prctl(self,*args): return -1\nctypes.CDLL=lambda *args,**kwargs: Denied()\n"
        proc = launch("open('effect','w').close()", self.root, source=prefix + SOURCE)
        self.owned.append(proc)
        self.assertEqual(proc.wait(timeout=4), 125)
        self.assertFalse((self.root / 'effect').exists())

    def test_worker_signal_preserved(self):
        proc = launch('import os,signal; os.kill(os.getpid(),signal.SIGTERM)', self.root)
        self.owned.append(proc)
        self.assertEqual(proc.wait(timeout=4), -signal.SIGTERM)

    def test_term_resistant_descendant_cannot_report_success(self):
        code = "import os,time,signal,pathlib\nif os.fork()==0:\n signal.signal(signal.SIGTERM,signal.SIG_IGN);pathlib.Path('child').write_text(str(os.getpid()));time.sleep(30)\nelse:\n while not pathlib.Path('child').exists(): time.sleep(.005)"
        proc = launch(code, self.root)
        self.owned.append(proc)
        self.assertNotEqual(proc.wait(timeout=4), 0)
        wait_stopped(proc.pid)

    def test_deadline_without_controller_monitor(self):
        code="import time;open('ready','w').close();time.sleep(1.5);open('late','w').close()"
        proc=launch(code,self.root,deadline_ms=550);self.owned.append(proc)
        self.assertNotEqual(proc.wait(timeout=4),0)
        self.assertTrue((self.root/'ready').exists());wait_stopped(proc.pid)
        time.sleep(1.1);self.assertFalse((self.root/'late').exists())

    def test_invalid_parent_start_never_spawns_worker(self):
        proc=launch("open('effect','w').close()",self.root,start=stat(os.getpid())[2]+1);self.owned.append(proc)
        self.assertEqual(proc.wait(timeout=4),125);self.assertFalse((self.root/'effect').exists())

    def test_launcher_exit_stops_remaining_in_group(self):
        code="import os,time\nif os.fork()==0:\n open('child','w').write(str(os.getpid()));time.sleep(30)\nelse:\n time.sleep(.1)"
        proc=launch(code,self.root);self.owned.append(proc)
        self.assertEqual(proc.wait(timeout=4),0)
        self.assertTrue((self.root/'child').exists());wait_stopped(proc.pid)

    def test_controller_death_after_spawn_stops_child_and_grandchild(self):
        # Controller intentionally exits without waiting/teardown after a
        # worker descendant is observed. Guardian runs the actual embedded code.
        code="import os,time\nif os.fork()==0:\n open('ready','w').write(str(os.getpid()));time.sleep(1.5);open('late','w').close()\nelse:\n time.sleep(30)"
        controller=r'''
import os,sys,subprocess,time,pathlib
source,python,worker=sys.argv[1:4]
raw=pathlib.Path('/proc/self/stat').read_bytes().rsplit(b') ',1)[1].split()
p=subprocess.Popen([python,'-I','-S','-c',source,str(os.getpid()),raw[19].decode(),str(time.time_ns()//1000000+3000),'150',python,'-c',worker],process_group=0,stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
pathlib.Path('guardian-pid').write_text(str(p.pid))
end=time.monotonic()+2
while time.monotonic()<end:
 if pathlib.Path('ready').exists(): os._exit(97)
 time.sleep(.005)
# No silent success; the test guardian has its own deadline even on this path.
os._exit(98)
'''
        proc=subprocess.Popen([PYTHON,'-I','-S','-c',controller,SOURCE,PYTHON,code],cwd=self.root,process_group=0,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL);self.owned.append(proc)
        self.assertEqual(proc.wait(timeout=5),97)
        group=int((self.root/'guardian-pid').read_text());wait_stopped(group)
        time.sleep(1.6);self.assertFalse((self.root/'late').exists())

    def test_guardian_inventory_accepts_unrelated_non_utf8_comm(self):
        helper=subprocess.Popen([PYTHON,'-c',"import ctypes,time; ctypes.CDLL(None).prctl(15,b'probe-\\xff',0,0,0);open('helper','w').close();time.sleep(5)"],cwd=self.root,process_group=0);self.owned.append(helper)
        end=time.monotonic()+2
        while not (self.root/'helper').exists() and time.monotonic()<end: time.sleep(.01)
        self.assertTrue((self.root/'helper').exists());self.assertIn(b'probe-\xff',Path(f'/proc/{helper.pid}/stat').read_bytes())
        proc=launch("print('ok')",self.root,pipes=True);self.owned.append(proc)
        out,err=proc.communicate(timeout=4);self.assertEqual((proc.returncode,out,err),(0,b'ok\n',b''));self.assertIsNone(helper.poll())


    def test_controller_death_preserves_durable_claim_and_blocks_retry(self):
        """Real guardian + migrated SQLite, without a Rust controller.

        A test controller commits the claim before spawn. Exit it abruptly
        between running observation and exit/effect receipt, with both a
        committed and an uncommitted observation transaction. Never invent
        teardown/usage evidence or use the SQL fixture as a native acceptance.
        """
        worker = ("import time,pathlib; pathlib.Path('effect').write_text('1');"
                  "time.sleep(1.5);pathlib.Path('late').touch()")
        controller = r'''
import json,os,pathlib,sqlite3,subprocess,sys,time
source,python,worker,committed=sys.argv[1:5]
db=sqlite3.connect('state.db')
db.execute('PRAGMA foreign_keys=ON')
db.execute('PRAGMA recursive_triggers=ON')
db.execute('PRAGMA synchronous=FULL')
assert db.execute("SELECT state FROM native_operations WHERE operation_id='op'").fetchone()==('claimed',)
assert db.execute("SELECT count(*) FROM dispatch_claims WHERE attempt_id='a'").fetchone()==(1,)
assert db.execute("SELECT state FROM budget_reservations WHERE attempt_id='a'").fetchone()==('held',)
raw=pathlib.Path('/proc/self/stat').read_bytes().rsplit(b') ',1)[1].split()
p=subprocess.Popen([python,'-I','-S','-c',source,str(os.getpid()),raw[19].decode(),str(time.time_ns()//1000000+5000),'150',python,'-c',worker],process_group=0,stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
pathlib.Path('guardian-pid').write_text(str(p.pid))
end=time.monotonic()+3
while not pathlib.Path('effect').exists():
    if time.monotonic()>=end: os._exit(98)
    time.sleep(.005)
fields=pathlib.Path(f'/proc/{p.pid}/stat').read_bytes().rsplit(b') ',1)[1].split()
boot=pathlib.Path('/proc/sys/kernel/random/boot_id').read_text().strip()
namespace=os.stat(f'/proc/{p.pid}/ns/pid').st_ino
identity=f'linux:{boot}:namespace:{namespace}:pid:{p.pid}:start:{int(fields[19])}:group:{int(fields[2])}'
db.execute('BEGIN IMMEDIATE')
db.execute("INSERT INTO native_observations VALUES('op','running',1,'running',?)",(json.dumps({'process_identity':identity}),))
db.execute("UPDATE native_operations SET state='running',process_identity=? WHERE operation_id='op'",(identity,))
if committed=='yes': db.commit()
os._exit(97)
'''
        for committed in (False, True):
            with self.subTest(committed=committed):
                workspace = self.root / ('committed' if committed else 'uncommitted')
                workspace.mkdir()
                db = lifecycle.connect(workspace / 'state.db')
                try:
                    lifecycle.initialize_case(db, claimed=True)
                    before = lifecycle.state(db, 'builder')
                finally:
                    db.close()
                proc = subprocess.Popen([PYTHON, '-I', '-S', '-c', controller, SOURCE, PYTHON,
                                         worker, 'yes' if committed else 'no'], cwd=workspace,
                                        process_group=0, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                self.owned.append(proc)
                self.assertEqual(proc.wait(timeout=5), 97)
                group = int((workspace / 'guardian-pid').read_text())
                wait_stopped(group)
                time.sleep(1.5)
                self.assertEqual((workspace / 'effect').read_text(), '1')
                self.assertFalse((workspace / 'late').exists())
                db = lifecycle.connect(workspace / 'state.db')
                try:
                    after = lifecycle.state(db, 'builder')
                    self.assertEqual(after[0], before[0])
                    self.assertEqual(after[1], (('running' if committed else 'claimed'), *before[1][1:]))
                    self.assertEqual(after[2:], before[2:])
                    self.assertEqual(db.execute('PRAGMA integrity_check').fetchall(), [('ok',)])
                    self.assertEqual(db.execute('PRAGMA foreign_key_check').fetchall(), [])
                    self.assertEqual(db.execute('SELECT count(*) FROM native_observations').fetchone(), (int(committed),))
                    self.assertEqual(db.execute('SELECT count(*) FROM dispatch_claims').fetchone(), (1,))
                    self.assertEqual(db.execute('SELECT teardown_confirmed,usage_complete,observed_tokens,effect_digest FROM native_operations').fetchone(), (0, 0, None, None))
                    for query, arguments, match in (
                        ('FAIL_ATTEMPT', ('failed','product','confirmed','a'), 'close native builder'),
                        ('SETTLE_BUDGET', (None,'unknown','a','r'), 'preserve unresolved native builder'),
                        ('BUMP_RUN_REVISION', ('r',1,2), 'unresolved native operation'),
                    ):
                        with self.assertRaisesRegex(sqlite3.IntegrityError, match), lifecycle.transaction(db):
                            lifecycle.q(db, query, arguments)
                        self.assertEqual(lifecycle.state(db, 'builder'), after)
                finally:
                    db.close()

    def test_embedded_fixture_pipeline_on_pinned_git_commit(self):
        """Real component integration, NOT Rust journal or snapshot execution.

        A test-owned repository/export/manifest supplies the input contract.
        Both embedded workers run in separate real guardians; the independent
        oracle reads the resulting bytes without trusting Builder completion.
        """
        git = shutil.which('git')
        self.assertIsNotNone(git, 'git required for controlled fixture integration')
        repository = self.root / 'repository'
        repository.mkdir()
        env = {'PATH': '/usr/bin:/bin', 'HOME': '/nonexistent', 'LANG': 'C.UTF-8',
               'GIT_CONFIG_NOSYSTEM': '1', 'GIT_CONFIG_GLOBAL': '/dev/null',
               'GIT_AUTHOR_NAME': 'Fixture Test', 'GIT_AUTHOR_EMAIL': 'fixture@example.invalid',
               'GIT_COMMITTER_NAME': 'Fixture Test', 'GIT_COMMITTER_EMAIL': 'fixture@example.invalid'}

        def git_command(*args):
            return subprocess.run([git, '-C', str(repository), *args], env=env, check=True,
                                  capture_output=True, timeout=5).stdout

        git_command('init', '-q', '--template=')
        (repository / 'value.txt').write_bytes(b'0\n')
        (repository / 'notes.txt').write_bytes(b'unchanged\n')
        git_command('add', 'value.txt', 'notes.txt')
        git_command('commit', '-qm', 'Controlled fixture base')
        commit = git_command('rev-parse', 'HEAD').decode().strip()
        tree = git_command('rev-parse', 'HEAD^{tree}').decode().strip()
        # A dirty checkout must not change the explicitly pinned base bytes.
        (repository / 'value.txt').write_bytes(b'dirty checkout\n')
        control = self.root / 'control'
        control.mkdir()
        builder = control / 'builder.py'
        checker = control / 'checker.py'
        builder.write_text(embedded_script('native_fixture.rs', 'BUILDER_SCRIPT'), encoding='utf-8')
        checker.write_text(embedded_script('checker.rs', 'CHECKER_SCRIPT'), encoding='utf-8')
        self.assertEqual(hashlib.sha256(checker.read_bytes()).hexdigest(), oracle.CHECKER_SHA256)
        contract = {'schema_version': 2, 'id': 'native-fixture-contract', 'version': 1,
                    'requirements': [{'criterion_id': 'value',
                                      'description': 'Frozen value.txt must contain exactly 42 followed by newline',
                                      'checker': {'verifier_id': 'independent-file-checker', 'version': '1',
                                                  'digest': oracle.CHECKER_SHA256},
                                      'expected': {'kind': 'boolean', 'value': True}, 'coverage': ['value.txt']}]}
        contract_digest = oracle.sha256(oracle.encoded(contract))
        for scenario, expected_value in (('pass', b'42\n'), ('fail', b'41\n'), ('missing', None),
                                         ('malformed-checker', b'42\n')):
            with self.subTest(scenario=scenario):
                workspace = self.root / scenario / 'builder'
                workspace.mkdir(parents=True)
                for name in ('value.txt', 'notes.txt'):
                    (workspace / name).write_bytes(git_command('show', f'{commit}:{name}'))
                self.assertEqual((workspace / 'value.txt').read_bytes(), b'0\n')
                proc = launch_worker([PYTHON, '-I', '-S', str(builder)], workspace, pipes=True)
                self.owned.append(proc)
                out, err = proc.communicate(oracle.encoded({'scenario': 'pass' if scenario == 'malformed-checker' else scenario}), timeout=5)
                self.assertEqual((proc.returncode, out, err), (0, b'{"schema_version":1,"completed":true}\n', b''))
                wait_stopped(proc.pid)
                candidate = workspace.parent / 'candidate'
                shutil.copytree(workspace, candidate)
                expected = {'notes.txt': b'unchanged\n', 'effect-count.txt': b'1'}
                if expected_value is not None:
                    expected['value.txt'] = expected_value
                manifest = oracle.encoded({'schema_version': 1, 'collector': 'git-raw-object-and-native-byte-collector-v1',
                                          'base': {'commit': commit, 'tree': tree},
                                          'files': [{'path': name, 'sha256': oracle.sha256(data), 'bytes': len(data), 'executable': False}
                                                    for name, data in sorted(expected.items())]})
                digest = oracle.sha256(manifest)
                verified = oracle.snapshot_bytes(candidate, manifest.decode(), digest)
                self.assertEqual(verified['oracle_observed'], expected_value == b'42\n')
                if scenario == 'malformed-checker':
                    command = [PYTHON, '-I', '-S', '-c', "print('DONE')"]
                else:
                    command = [PYTHON, '-I', '-S', str(checker)]
                qa = launch_worker(command, candidate, pipes=True)
                self.owned.append(qa)
                out, err = qa.communicate(oracle.encoded({'candidate_digest': digest, 'contract_digest': contract_digest,
                                                         'expected_sha256': oracle.VALUE_SHA256}), timeout=5)
                wait_stopped(qa.pid)
                self.assertNotEqual(proc.pid, qa.pid)
                self.assertEqual(err, b'')
                if scenario == 'malformed-checker':
                    self.assertEqual((qa.returncode, out), (0, b'DONE\n'))
                    with self.assertRaises(oracle.VerificationError):
                        oracle.parsed(out, 'checker')
                else:
                    observed = expected_value == b'42\n'
                    self.assertEqual(qa.returncode, 0 if observed else 1)
                    self.assertEqual(oracle.parsed(out, 'checker'), {
                        'schema_version': 1, 'candidate_digest': digest, 'contract_digest': contract_digest,
                        'criterion_id': 'value', 'coverage': ['value.txt'], 'observed': observed,
                        'actual_sha256': None if expected_value is None else oracle.sha256(expected_value)})
                # Checker and independent snapshot must agree on unchanged
                # candidate bytes; a later mutation cannot reuse this proof.
                self.assertEqual(oracle.snapshot_bytes(candidate, manifest.decode(), digest), verified)
                if scenario == 'pass':
                    (candidate / 'value.txt').write_bytes(b'41\n')
                    with self.assertRaisesRegex(oracle.VerificationError, 'actual candidate bytes'):
                        oracle.snapshot_bytes(candidate, manifest.decode(), digest)
        self.assertEqual((repository / 'value.txt').read_bytes(), b'dirty checkout\n')
        self.assertEqual(git_command('rev-parse', 'HEAD').decode().strip(), commit)


if __name__=='__main__': unittest.main(verbosity=2)
