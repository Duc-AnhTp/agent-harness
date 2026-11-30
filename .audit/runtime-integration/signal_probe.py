import json, os, pathlib, signal, tempfile, time, sys
sys.path.insert(0,str(pathlib.Path.cwd()/'scripts'))
from test_native_guardian import launch, SOURCE, wait_stopped

def wait_ready(root):
    deadline=time.monotonic()+3
    while not (root/'ready').exists():
        if time.monotonic()>deadline: raise TimeoutError('worker readiness')
        time.sleep(.005)

results=[]
with tempfile.TemporaryDirectory() as t:
    root=pathlib.Path(t)
    # Real SIGTERM delivered before Popen, using a deterministic injection at
    # installation of the guardian's handler. Only test-owned PID is signalled.
    prefix='''import os,signal
original_signal=signal.signal
def hooked(sig, handler):
    result=original_signal(sig,handler)
    if sig==signal.SIGTERM and callable(handler):
        os.kill(os.getpid(),signal.SIGTERM)
    return result
signal.signal=hooked
'''
    proc=launch("open('effect','w').close()",root,source=prefix+SOURCE)
    rc=proc.wait(timeout=5);wait_stopped(proc.pid)
    results.append(dict(case='cancel_before_spawn',exit_code=rc,effect=(root/'effect').exists()))
with tempfile.TemporaryDirectory() as t:
    root=pathlib.Path(t)
    proc=launch("import signal,time,sys\nsignal.signal(signal.SIGTERM, lambda *_: sys.exit(0))\nopen('ready','w').close()\nwhile True: time.sleep(.01)",root)
    try:
        wait_ready(root);os.killpg(proc.pid,signal.SIGTERM);rc=proc.wait(timeout=5);wait_stopped(proc.pid)
        results.append(dict(case='worker_term_handler_exits_zero',exit_code=rc))
    finally:
        if proc.poll() is None:os.killpg(proc.pid,signal.SIGKILL);proc.wait(timeout=5)
with tempfile.TemporaryDirectory() as t:
    root=pathlib.Path(t)
    prefix='import signal; signal.pthread_sigmask(signal.SIG_BLOCK,{signal.SIGTERM})\n'
    proc=launch("import signal,json; print(json.dumps({'term_blocked':signal.SIGTERM in signal.pthread_sigmask(signal.SIG_BLOCK,[])}))",root,source=prefix+SOURCE,pipes=True)
    out,err=proc.communicate(timeout=5);wait_stopped(proc.pid)
    results.append(dict(case='inherited_blocked_term',exit_code=proc.returncode,worker=json.loads(out),stderr=err.decode()))
print(json.dumps(results,indent=2))
