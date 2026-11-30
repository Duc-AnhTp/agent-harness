//! Bounded, deadline-limited read-only tool probes. Never used for agent execution.
use crate::records::invalid;
use harness_application::persistence::StoreError;
use std::io::{self, Read};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

pub(crate) struct Output {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
}

pub(crate) fn capture(command: Command, limit: usize) -> Result<Output, StoreError> {
    capture_for(command, limit, Duration::from_secs(10))
}

fn capture_for(
    mut command: Command,
    limit: usize,
    timeout: Duration,
) -> Result<Output, StoreError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let deadline = Instant::now() + timeout;
    let mut child = command.spawn().map_err(invalid)?;
    match collect(&mut child, limit, deadline) {
        Ok(output) => Ok(output),
        Err(error) => match abort(&mut child) {
            Ok(()) => Err(error),
            Err(cleanup) => Err(invalid(format!(
                "{error}; probe cleanup not confirmed: {cleanup}"
            ))),
        },
    }
}

fn collect(child: &mut Child, limit: usize, deadline: Instant) -> Result<Output, StoreError> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| invalid("missing probe stdout"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| invalid("missing probe stderr"))?;
    // A descendant retaining a pipe must not retain a Linux reader thread
    // indefinitely. Other platforms bound the caller via result channels,
    // but their blocking pipe readers and descendant cleanup are not verified.
    #[cfg(target_os = "linux")]
    {
        nonblocking(&stdout)?;
        nonblocking(&stderr)?;
    }
    let out = reader(stdout, limit, deadline)?;
    let err = reader(stderr, 8192, deadline)?;
    let mut stdout = None;
    let mut stderr = None;
    loop {
        if Instant::now() >= deadline {
            return Err(invalid("read-only probe exceeded time bound"));
        }
        receive(&out, &mut stdout)?;
        receive(&err, &mut stderr)?;
        // Do not reap a leader while its pipes are still open. On Linux its
        // waitable PID pins group ownership for timeout/overflow cleanup.
        let status = if stdout.is_some() && stderr.is_some() {
            child.try_wait().map_err(invalid)?
        } else {
            None
        };
        if let Some(status) = status {
            return Ok(Output {
                status,
                stdout: stdout.ok_or_else(|| invalid("missing collected stdout"))?,
            });
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[cfg(target_os = "linux")]
fn nonblocking(pipe: &impl std::os::fd::AsFd) -> Result<(), StoreError> {
    use rustix::fs::{fcntl_getfl, fcntl_setfl, OFlags};
    let flags = fcntl_getfl(pipe).map_err(invalid)?;
    fcntl_setfl(pipe, flags | OFlags::NONBLOCK).map_err(invalid)
}

fn reader(
    pipe: impl Read + Send + 'static,
    limit: usize,
    deadline: Instant,
) -> Result<Receiver<io::Result<Vec<u8>>>, StoreError> {
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("bounded-probe-output".into())
        .spawn(move || {
            let _ = tx.send(drain(pipe, limit, deadline));
        })
        .map_err(invalid)?;
    Ok(rx)
}

fn receive(
    reader: &Receiver<io::Result<Vec<u8>>>,
    result: &mut Option<Vec<u8>>,
) -> Result<(), StoreError> {
    if result.is_none() {
        match reader.try_recv() {
            Ok(bytes) => *result = Some(bytes.map_err(invalid)?),
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => return Err(invalid("probe reader disconnected")),
        }
    }
    Ok(())
}

fn drain(mut pipe: impl Read, limit: usize, deadline: Instant) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut buffer = [0_u8; 8192];
    loop {
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "probe pipe deadline",
            ));
        }
        let n = match pipe.read(&mut buffer) {
            Ok(0) => return Ok(bytes),
            Ok(n) => n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            Err(error) => return Err(error),
        };
        if n > limit.saturating_sub(bytes.len()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "probe output limit exceeded",
            ));
        }
        bytes.extend_from_slice(&buffer[..n]);
    }
}

fn abort(child: &mut Child) -> Result<(), StoreError> {
    #[cfg(target_os = "linux")]
    let group_failure = {
        use rustix::process::{kill_process_group, waitid, Pid, Signal, WaitId, WaitIdOptions};
        let raw = i32::try_from(child.id()).map_err(invalid)?;
        let pid = Pid::from_raw(raw)
            .filter(|_| raw > 1)
            .ok_or_else(|| invalid("invalid probe process group"))?;
        // Do not signal a numerical group if the leader is no longer our
        // waitable child (e.g. inherited SIGCHLD=SIG_IGN). The probe requires
        // exclusive ownership of its child, not a concurrent external reaper.
        let _ = waitid(
            WaitId::Pid(pid),
            WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
        )
        .map_err(invalid)?;
        kill_process_group(pid, Signal::KILL)
            .err()
            .filter(|error| *error != rustix::io::Errno::SRCH)
    };
    // The direct child may have changed its group. Never signal a group after
    // reaping the leader. This is probe cleanup, not a security sandbox.
    let _ = child.kill();
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        if child.try_wait().map_err(invalid)?.is_some() {
            break;
        }
        if Instant::now() >= deadline {
            return Err(invalid("probe leader not reaped after termination"));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    #[cfg(target_os = "linux")]
    if let Some(error) = group_failure {
        return Err(invalid(error));
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn python(code: &str) -> Command {
        let mut command = Command::new("/usr/bin/python3");
        command.args(["-I", "-S", "-c", code]);
        command
    }

    #[test]
    fn probe_preserves_bytes_and_nonzero_exit() {
        let output = capture_for(
            python("import sys; print('result'); print('diagnostic',file=sys.stderr); sys.exit(7)"),
            1024,
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(output.stdout.as_slice(), b"result\n");
        assert_eq!(output.status.code(), Some(7));
    }

    #[test]
    fn probe_rejects_overflow_on_both_streams() {
        for stream in ["stdout", "stderr"] {
            let output = capture_for(
                python(&format!("import sys; sys.{stream}.write('x'*16384)")),
                1024,
                Duration::from_secs(5),
            );
            assert!(output.is_err());
        }
    }

    #[test]
    fn probe_deadline_includes_pipes_retained_after_leader_exit() {
        let temp = tempfile::tempdir().unwrap();
        let mut command = python(
            "import os,pathlib,time\nif os.fork()==0:\n time.sleep(2); pathlib.Path('late').touch(); os._exit(0)\npathlib.Path('leader').touch()\nprint('leader exited',flush=True)",
        );
        command.current_dir(temp.path());
        let started = Instant::now();
        let result = capture_for(command, 1024, Duration::from_millis(750));
        assert!(result.is_err());
        assert!(temp.path().join("leader").is_file());
        assert!(started.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_secs(2));
        assert!(!temp.path().join("late").exists());
    }

    #[test]
    fn probe_deadline_also_bounds_leader_with_closed_pipes() {
        let temp = tempfile::tempdir().unwrap();
        let mut command = python(
            "import os,pathlib,time\npathlib.Path('ready').touch()\nos.close(1); os.close(2)\ntime.sleep(2); pathlib.Path('late').touch()",
        );
        command.current_dir(temp.path());
        let result = capture_for(command, 1024, Duration::from_millis(750));
        assert!(result.is_err());
        assert!(temp.path().join("ready").is_file());
        std::thread::sleep(Duration::from_secs(2));
        assert!(!temp.path().join("late").exists());
    }
}
