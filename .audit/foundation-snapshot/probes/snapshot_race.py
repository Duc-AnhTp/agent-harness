"""Deterministic fault injection against the actual snapshot reader."""
import hashlib, json, os, pathlib, subprocess, sys, tempfile
from unittest.mock import patch
ROOT = pathlib.Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT/'scripts'))
import verify_native_run as oracle

def make(root):
    data={'effect-count.txt':b'1','value.txt':b'42\n'}
    root.mkdir()
    for path, content in data.items(): (root/path).write_bytes(content)
    manifest={'schema_version':1,'collector':'git-raw-object-and-native-byte-collector-v1','base':{'commit':'a'*40,'tree':'b'*40},'files':[{'path':p,'sha256':hashlib.sha256(v).hexdigest(),'bytes':len(v),'executable':False} for p,v in sorted(data.items())]}
    text=json.dumps(manifest,separators=(',',':'))
    return text, hashlib.sha256(text.encode()).hexdigest()

def child(kind):
    with tempfile.TemporaryDirectory() as td:
        root=pathlib.Path(td)/'candidate'
        text,digest=make(root); actual_open=os.open; actual_sha=oracle.sha256; fired=False
        def injected_open(path, flags, *args, **kw):
            nonlocal fired
            if kind=='fifo' and path=='value.txt' and kw.get('dir_fd') is not None and not fired:
                fired=True
                (root/'value.txt').unlink(); os.mkfifo(root/'value.txt')
            return actual_open(path,flags,*args,**kw)
        def injected_sha(data):
            nonlocal fired
            if kind=='replace-root' and data==b'42\n' and not fired:
                fired=True
                root.rename(root.with_name('retired'))
                root.mkdir(); (root/'value.txt').write_bytes(b'41\n'); (root/'effect-count.txt').write_bytes(b'1')
            return actual_sha(data)
        with patch.object(oracle.os,'open',side_effect=injected_open), patch.object(oracle,'sha256',side_effect=injected_sha):
            try:
                report=oracle.snapshot_bytes(root,text,digest)
            except (oracle.VerificationError,OSError) as e:
                print(json.dumps({'fault_injected':fired,'accepted':False,'error':str(e)})); return
            print(json.dumps({'fault_injected':fired,'accepted':True,'current_value':(root/'value.txt').read_text(),'report':report}))

if __name__=='__main__':
    if len(sys.argv)>1: child(sys.argv[1]); sys.exit()
    out={}
    for kind in ('fifo','replace-root'):
        try:
            p=subprocess.run([sys.executable,__file__,kind],capture_output=True,text=True,timeout=2)
            out[kind]={'returncode':p.returncode,'stdout':p.stdout,'stderr':p.stderr}
        except subprocess.TimeoutExpired as e:
            out[kind]={'timeout':True,'seconds':e.timeout}
    print(json.dumps(out,indent=2))
