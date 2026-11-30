"""OS mechanism demonstration; not execution of bounded_command.rs.
Uses only test-owned subprocess groups and waits for them. No external writes.
"""
import ctypes
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

WORKER = """import os,pathlib,time,sys
if os.fork() == 0:
    time.sleep(2.0)
    pathlib.Path('late').write_text('late', encoding='utf-8')
    os._exit(0)
print('leader exited', flush=True)
"""


def trial(root, preserve_owner):
    start = time.monotonic()
    child = subprocess.Popen([sys.executable, '-c', WORKER], cwd=root,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                             start_new_session=True)
    if preserve_owner:
        # Test-only OS counterpart of the proposed Linux owner check.
        deadline = start + .75
        while os.waitid(os.P_PID, child.pid, os.WEXITED | os.WNOHANG | os.WNOWAIT) is None:
            if time.monotonic() >= deadline:
                break
            time.sleep(.005)
        leader_exit_ms = round((time.monotonic() - start) * 1000, 2)
        time.sleep(max(0, deadline - time.monotonic()))
        os.killpg(child.pid, 9)  # leader has not been reaped
        stdout, stderr = child.communicate(timeout=5)
    else:
        child.wait(timeout=3)
        leader_exit_ms = round((time.monotonic() - start) * 1000, 2)
        # Equivalent to the old unbounded reader join after leader wait.
        stdout, stderr = child.communicate(timeout=5)
    elapsed = round((time.monotonic() - start) * 1000, 2)
    time.sleep(2.05)
    return {'leader_exit_ms': leader_exit_ms, 'elapsed_ms': elapsed,
            'late_effect': (root / 'late').exists(), 'leader_exit_code': child.returncode,
            'stdout': stdout.decode(), 'stderr': stderr.decode()}


assert ctypes.CDLL(None, use_errno=True).prctl(36, 1, 0, 0, 0) == 0
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    (root/'old').mkdir(); (root/'owner').mkdir()
    old = trial(root/'old', False)
    owned = trial(root/'owner', True)
    assert old['elapsed_ms'] > 1500 and old['late_effect']
    assert owned['elapsed_ms'] < 1800 and not owned['late_effect']
    while True:
        try: os.waitpid(-1, 0)
        except ChildProcessError: break
    print(json.dumps({'scope': 'OS mechanism reproduction, not Rust executable or regression pass',
                      'requested_deadline_ms': 750, 'old_wait_then_drain': old,
                      'owner_pinned_group_abort': owned}, indent=2))
