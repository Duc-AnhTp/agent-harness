import hashlib,json,pathlib,sys
cfg=json.load(sys.stdin)
root=pathlib.Path.cwd().resolve()
target=root/'value.txt'
actual=None
try:
    if not target.is_symlink() and target.is_file() and target.stat().st_size<=2097152:
        actual=hashlib.sha256(target.read_bytes()).hexdigest()
except OSError:
    pass
ok=actual==cfg['expected_sha256']
record={'schema_version':1,'candidate_digest':cfg['candidate_digest'],'contract_digest':cfg['contract_digest'],'criterion_id':'value','coverage':['value.txt'],'observed':ok,'actual_sha256':actual}
print(json.dumps(record,separators=(',',':')))
sys.exit(0 if ok else 1)
