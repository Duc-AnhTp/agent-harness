"""Trusted Linux controlled-fixture guardian, embedded by the Rust adapter.

Owns a fresh process group; no sandbox or arbitrary-program security claim.
Parent loss or deadline kills this exact still-owned group, including guardian.
Never signals a PID/PGID recovered from persisted state. The controller must
still require a durable exit/effect/usage receipt; guardian exit is not proof.
"""
import ctypes
import os
import signal
import subprocess
import sys
import time


def proc_fields(pid):
    with open(f'/proc/{pid}/stat', 'rb') as stream:
        raw = stream.read()
    prefix, separator, suffix = raw.rpartition(b') ')
    if not separator or b' (' not in prefix:
        raise ValueError('invalid proc stat')
    fields = suffix.decode('ascii').split()
    return fields[0], int(fields[2]), int(fields[19])


def parent_alive(pid, start):
    if os.getppid() != pid:
        return False
    try:
        state, _, actual = proc_fields(pid)
        return state not in ('Z', 'X') and actual == start
    except (OSError, ValueError, IndexError):
        return False


def live_members(group):
    # Failure to obtain a complete inventory cannot permit a clean exit.
    with os.scandir('/proc') as entries:
        for entry in entries:
            if not entry.name.isascii() or not entry.name.isdigit():
                continue
            pid = int(entry.name)
            if pid == group:
                continue
            try:
                state, actual, _ = proc_fields(pid)
            except FileNotFoundError:
                continue
            if actual == group and state not in ('Z', 'X'):
                return True
    return False


def become_subreaper():
    # PR_SET_CHILD_SUBREAPER: receive descendants orphaned by the worker.
    # Fail before spawn when this host cannot supply the required capability.
    try:
        return ctypes.CDLL(None, use_errno=True).prctl(36, 1, 0, 0, 0) == 0
    except (OSError, AttributeError):
        return False


def has_children():
    # Called only after Popen has reaped its own direct worker. Otherwise
    # waitpid(-1) could steal its exit status from Popen.
    while True:
        try:
            pid, _ = os.waitpid(-1, os.WNOHANG)
        except ChildProcessError:
            return False
        if pid == 0:
            return True


def main():
    # Trusted Rust composition supplies these arguments as argv, not a shell.
    parent, start, deadline_ms, grace_ms = map(int, sys.argv[1:5])
    if len(sys.argv) < 6 or parent <= 1 or start <= 0 or not 0 < grace_ms <= 5000:
        return 125
    group = os.getpid()
    if group <= 1 or os.getpgrp() != group:
        return 125  # Never signal an inherited or unrelated group.
    remaining = deadline_ms / 1000 - time.time()
    if not 0 < remaining <= 86400 or not parent_alive(parent, start):
        return 125
    deadline = time.monotonic() + remaining
    def should_stop():
        return time.monotonic() >= deadline or time.time_ns() // 1_000_000 >= deadline_ms or not parent_alive(parent, start)
    def kill_group():
        os.killpg(group, signal.SIGKILL)
        os._exit(125)  # SIGKILL normally prevents execution from reaching here.
    # Inherited SIGCHLD=SIG_IGN can discard the worker's real exit status.
    signal.signal(signal.SIGCHLD, signal.SIG_DFL)
    if not become_subreaper():
        return 125
    # A caught handler is reset by exec for the worker. Latch TERM during
    # admission/execution: a worker that traps TERM and exits zero must not
    # turn a cancellation into a successful completion. TERM sent by the
    # guardian itself during normal post-exit cleanup is not cancellation.
    termination_requested = False
    cleaning_up = False

    def request_stop(*_):
        nonlocal termination_requested
        if not cleaning_up:
            termination_requested = True

    signal.signal(signal.SIGTERM, request_stop)
    # exec inherits the parent's signal mask, not just dispositions. Ensure
    # pending TERM is observed before admission and the worker can receive it.
    signal.pthread_sigmask(signal.SIG_UNBLOCK, {signal.SIGTERM, signal.SIGCHLD})
    safe_to_exit = False
    try:
        if should_stop() or termination_requested:
            safe_to_exit = True
            return 125
        # Worker stays in guardian's group; only fixed trusted fixture code is
        # supported. It receives inherited stdin/stdout/stderr, not control DB.
        worker = subprocess.Popen(sys.argv[5:], close_fds=True)
        termination_deadline = None
        while True:
            if should_stop():
                kill_group()
            code = worker.poll()
            if code is not None:
                break
            if termination_requested:
                if termination_deadline is None:
                    termination_deadline = min(deadline, time.monotonic() + grace_ms / 1000)
                    # A direct TERM to the guardian must also stop its worker.
                    os.killpg(group, signal.SIGTERM)
                if time.monotonic() >= termination_deadline:
                    kill_group()
            time.sleep(0.002)
        cleaning_up = True

        def outstanding_children():
            return has_children() or live_members(group)

        if outstanding_children():
            os.killpg(group, signal.SIGTERM)
            grace = min(deadline, time.monotonic() + grace_ms / 1000)
            if termination_deadline is not None:
                grace = min(grace, termination_deadline)
            while outstanding_children():
                if should_stop() or time.monotonic() >= grace:
                    kill_group()
                time.sleep(0.002)
        if should_stop():
            kill_group()
        safe_to_exit = True
        if code == 0 and termination_requested:
            code = -signal.SIGTERM
        if code < 0:
            signum = -code
            if signum not in (signal.SIGKILL, signal.SIGSTOP):
                signal.signal(signum, signal.SIG_DFL)
                signal.pthread_sigmask(signal.SIG_UNBLOCK, {signum})
            # Preserve signal termination even if the guardian inherited a
            # blocked mask for the signal that actually killed the worker.
            os.kill(group, signum)
            return 128 + signum
        return code
    finally:
        # Unexpected errors after Popen may leave a running worker. Do not
        # relinquish group ownership without attempting exact group cleanup.
        if not safe_to_exit:
            kill_group()


if __name__ == '__main__':
    raise SystemExit(main())
