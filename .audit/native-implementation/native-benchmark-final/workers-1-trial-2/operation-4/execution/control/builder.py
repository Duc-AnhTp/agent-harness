import json,pathlib,sys
cfg=json.load(sys.stdin)
root=pathlib.Path.cwd()
target=root/'value.txt'
if cfg['scenario']=='missing':
    target.unlink(missing_ok=True)
else:
    target.write_text('42\n' if cfg['scenario']=='pass' else '41\n',encoding='utf-8')
count=root/'effect-count.txt'
previous=int(count.read_text()) if count.exists() else 0
count.write_text(str(previous+1),encoding='utf-8')
print('{"schema_version":1,"completed":true}')
