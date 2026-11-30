from pathlib import Path
import re, json, hashlib, zipfile
import argparse
parser=argparse.ArgumentParser(description='Compare the structural refactor to its exact input ZIP')
parser.add_argument('archive',type=Path)
parser.add_argument('--root',type=Path,default=Path(__file__).resolve().parents[2])
args=parser.parse_args()
root=args.root.resolve()
archive=args.archive.resolve()
A='crates/harness-application/src/'; D='crates/harness-adapters/src/'; T='crates/harness-adapters/tests/'
with zipfile.ZipFile(archive) as z:
 old={n.removeprefix('rust-agent-harness/'):z.read(n) for n in z.namelist() if not n.endswith('/')}
new={p.relative_to(root).as_posix():p.read_bytes() for p in root.rglob('*') if p.is_file() and '__pycache__' not in p.parts and p.suffix!='.pyc'}
def text(source,name): return source[name].decode('utf-8')
def fn(s,name,indent=4):
 p=re.compile(r'(?m)^'+(' '*indent)+r'(?:pub(?:\([^)]*\))? )?(?:async )?fn '+name+r'\s*\(')
 m=p.search(s); assert m,name
 end=re.search(r'(?m)^'+(' '*indent)+r'}\s*$',s[m.end():]); assert end,name
 return s[m.start():m.end()+end.start()+indent+1].strip()
def norm(s):
 # Only for structural relocation checks. Not a compiler or behavioral proof.
 return re.sub(r'\s+','',re.sub(r'\bpub\(super\)\s+','',s))
checks=[]
def same(label,a,b,normalise=False):
 ok=norm(a)==norm(b) if normalise else a==b
 checks.append({'check':label,'passed':ok,'comparison':'text_normalized' if normalise else 'exact'})
 if not ok: print('MISMATCH',label)
# exact original implementations / transactional commands preserved.
for file,methods in [(D+'sqlite/store.rs',['create_run','load_run','load_contract','begin_attempt','load_attempt_lease','inspect_dispatch','claim_dispatch','freeze_candidate','load_verification_lease','acknowledge_retry','begin_verification','claim_verification_dispatch','inspect_verification_dispatch','abandon_unclaimed_verification','interrupt_verification','commit_verification','record_failure']), (D+'sqlite/native.rs',['prepare_native','claim_native','load_native','list_native','observe_native','issue_continuation','claim_continuation']), (D+'native_fixture.rs',['prepare_builder','collect_builder','prepare_checker','collect_checker','receipt_digest','receipt_bytes']), (D+'native_process/mod.rs',['capability','start','inspect','inspect_tree'])]:
 for name in methods: same(file+':'+name,fn(text(old,file),name),fn(text(new,file),name))
# moved SQLite helpers (visibility changes only; install_policy method remains public).
for file,methods in [('schema.rs',['ensure_schema','migrate_schema','validate_schema_history','validate_foreign_keys']),('connection.rs',['connect','db']),('policy.rs',['current_policy']),('journal.rs',['append_event']),('projection.rs',['run_view','assert_lease'])]:
 for name in methods:
  same('sqlite/'+file+':'+name,fn(text(old,D+'sqlite/mod.rs'),name,0),fn(text(new,D+'sqlite/'+file),name,0),True)
same('sqlite/policy.rs:install_policy',fn(text(old,D+'sqlite/mod.rs'),'install_policy'),fn(text(new,D+'sqlite/policy.rs'),'install_policy'))
# Original coordinator and driver calls, after only known dependency rewiring.
s=text(old,A+'native_run.rs'); driver=text(new,A+'native_run/driver.rs'); co=text(new,A+'native_run.rs')
for name in ['execute','complete','quarantine']:
 a=fn(s,name)
 if name=='execute': a=a.replace('self.journal','self.dispatch',1).replace('NativeDispatchPermit::claim(self.journal,','NativeDispatchPermit::claim(self.dispatch,')
 a=a.replace('.journal\n','.observations\n').replace('self.stages.receipt_digest','self.receipt_codec.receipt_digest').replace('self.stages.receipt_bytes','self.receipt_codec.receipt_bytes')
 same('native driver:'+name,a,fn(driver,name),True)
a=fn(s,'run_once'); a=a.replace('self.supervisor.capability','self.execution.capability').replace('self.stages.prepare_builder','self.builder.prepare_builder').replace('.stages\n            .collect_builder','.builder\n            .collect_builder').replace('.stages\n            .prepare_checker','.checker\n            .prepare_checker').replace('.stages\n            .collect_checker','.checker\n            .collect_checker').replace('self\n            .execute(', 'self\n            .execution\n            .execute(').replace('self\n            .complete(', 'self\n            .execution\n            .complete(').replace('self.quarantine(', 'self.execution.quarantine(').replace('self.checkpoints\n            .reached(', 'self.execution.checkpoint(')
same('native coordinator:run_once',a,fn(co,'run_once'),True)
for name in ['inspect','reconcile_stopped']:
 a=fn(text(old,A+'native_recovery.rs'),name).replace('self.journal.load_native','self.reader.load_native').replace('self.supervisor.inspect_tree','self.inventory.inspect_tree').replace('.journal\n            .observe_native','.observations\n            .observe_native').replace('self.inspect(operation_id)','self.inspection.inspect(operation_id)')
 same('native recovery:'+name,a,fn(text(new,A+'native_recovery.rs'),name),True)
for name,orig in [('identity_text',A+'native_run.rs'),('parse_process_identity',A+'native_recovery.rs')]:
 same('identity codec:'+name,fn(text(old,orig),name,0),fn(text(new,A+'native_process/identity.rs'),name,0))
immutable=[p for p in old if p.startswith('migrations/') or p.endswith('Cargo.toml') or p in ['Cargo.lock','rust-toolchain.toml']]
for name in sorted(immutable):same(name,old[name],new[name])
# All historical evidence files except the intentionally advanced audit state remain identical.
historical=[p for p in old if p.startswith('.audit/') and p!='.audit/REFACTOR_LOOP_STATE.md']
changed_history=[p for p in historical if old[p]!=new.get(p)]
checks.append({'check':'historical audit evidence preserved','passed':not changed_history,'files':len(historical),'changed':changed_history})
checks.append({'check':'all original files retained','passed':not (set(old)-set(new)),'missing':sorted(set(old)-set(new))})
# Confirm the unchanged existing Rust tests: only trait imports/composition updates,
# no automated semantic equivalence claim for integration tests.
result={'input_archive_sha256':hashlib.sha256(archive.read_bytes()).hexdigest(),'scope':'Structural comparison of moved bodies, known call-site rewiring and immutable inputs; not compiler or runtime conformance','checks':checks,'passed':sum(c['passed'] for c in checks),'failed':sum(not c['passed'] for c in checks)}
(root/'.audit/architecture-refactor/source-preservation.json').write_text(json.dumps(result,indent=2)+'\n')
print('source preservation:',result['passed'],'passed;',result['failed'],'failed')
assert result['failed']==0
