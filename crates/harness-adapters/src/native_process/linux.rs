use super::io::Pipes;
use super::{invalid, sandbox, unix_ms};
use harness_application::execution::{BoxFuture, Termination};
use harness_application::native_journal::NativeDispatchPermit;
use harness_application::native_process::{
    IsolationProfile, ProcessCancellation, ProcessError, ProcessErrorKind, ProcessIdentity,
    ProcessObservation, ProcessReceipt, ProcessStopCause, ProcessTreeObservation, SpawnRequest,
    SupervisedProcess, TeardownScope,
};
use rustix::process::{kill_process_group, Pid, Signal};
use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Child, Stdio};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tokio::sync::{oneshot, OwnedSemaphorePermit};

struct Stat {
    state: char,
    group: u32,
    start_ticks: u64,
}

/// Child::drop does not terminate or reap. Keep cleanup attached to ownership
/// until an observed exit has been reaped, including every early error path.
/// A failed observation still returns Unknown; cleanup is never effect proof.
struct ChildCleanup {
    child: Child,
    reaped: bool,
}
impl Drop for ChildCleanup {
    fn drop(&mut self) {
        if !self.reaped {
            let _ = signal_owned_group(&self.child, Signal::KILL);
            let _ = self.child.kill();
            // Retain the admission slot until the owned leader is reaped. On
            // an uninterruptible OS process this worker remains occupied;
            // callers must never infer termination from a cancelled future.
            let _ = self.child.wait();
        }
    }
}

pub(crate) fn start(
    request: SpawnRequest,
    permit: NativeDispatchPermit,
    slot: OwnedSemaphorePermit,
) -> Result<Box<dyn SupervisedProcess>, ProcessError> {
    let parent_start_ticks = stat(std::process::id())
        .map_err(|_| {
            invalid(
                ProcessErrorKind::CapabilityUnavailable,
                "controller_identity_unavailable",
            )
        })?
        .start_ticks;
    let mut command = sandbox::command(&request, parent_start_ticks)?;
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    let mut child = command
        .spawn()
        .map_err(|_| invalid(ProcessErrorKind::SpawnFailed, "native_spawn_failed"))?;
    let identity = match identity(child.id()) {
        Ok(identity) => identity,
        Err(_) => {
            // The Child object retains this PID; kill addresses that child,
            // never a guessed/reloaded PID. The durable outcome remains unknown.
            let _ = signal_owned_group(&child, Signal::KILL);
            let _ = child.kill();
            let _ = child.wait();
            return Err(ProcessError::unknown("spawn_identity_unavailable"));
        }
    };
    if identity.process_group_id != identity.pid || identity.pid <= 1 {
        let _ = child.kill();
        let _ = child.wait();
        return Err(ProcessError::unknown("spawn_group_identity_invalid"));
    }
    let pipes = match Pipes::start(
        &mut child,
        request.stdin.clone(),
        request.stdout_limit,
        request.stderr_limit,
    ) {
        Ok(pipes) => pipes,
        Err(error) => {
            let _ = signal_owned_group(&child, Signal::KILL);
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    let cancellation = request.cancellation.clone();
    let operation_id = permit.operation_id().to_owned();
    let session_identity = identity.clone();
    let (tx, receiver) = oneshot::channel();
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let result = monitor(child, identity, pipes, request, permit);
        let _ = tx.send(result);
    });
    Ok(Box::new(Session {
        identity: session_identity,
        operation_id,
        cancellation,
        receiver: Some(receiver),
        finished: false,
    }))
}

struct Session {
    identity: ProcessIdentity,
    operation_id: String,
    cancellation: ProcessCancellation,
    receiver: Option<oneshot::Receiver<Result<ProcessReceipt, ProcessError>>>,
    finished: bool,
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.finished {
            self.cancellation.cancel();
        }
    }
}

impl SupervisedProcess for Session {
    fn identity(&self) -> &ProcessIdentity {
        &self.identity
    }
    fn operation_id(&self) -> &str {
        &self.operation_id
    }
    fn cancel(&self) {
        self.cancellation.cancel();
    }
    fn finish(mut self: Box<Self>) -> BoxFuture<'static, Result<ProcessReceipt, ProcessError>> {
        Box::pin(async move {
            let receiver = self
                .receiver
                .take()
                .ok_or_else(|| ProcessError::unknown("finish_already_consumed"))?;
            let result = receiver
                .await
                .map_err(|_| ProcessError::unknown("process_monitor_lost"))?;
            self.finished = true;
            result
        })
    }
}

fn monitor(
    child: Child,
    identity: ProcessIdentity,
    pipes: Pipes,
    request: SpawnRequest,
    permit: NativeDispatchPermit,
) -> Result<ProcessReceipt, ProcessError> {
    let mut owned = ChildCleanup {
        child,
        reaped: false,
    };
    let started = Instant::now();
    let remaining = request.deadline_unix_ms.saturating_sub(unix_ms()?);
    let deadline = started + Duration::from_millis(remaining);
    let grace = Duration::from_millis(request.termination_grace_ms);
    let mut leader_peak_rss_bytes = 0;
    let stop_cause = loop {
        leader_peak_rss_bytes = leader_peak_rss_bytes.max(peak_rss(identity.pid));
        if request.cancellation.is_cancelled() {
            break ProcessStopCause::Cancelled;
        }
        if Instant::now() >= deadline {
            break ProcessStopCause::TimedOut;
        }
        // Preserve the leader as a zombie until group cleanup is complete.
        // Calling Child::try_wait here would reap it and permit PID/PGID reuse.
        match inspect(&identity) {
            ProcessObservation::Exited => break ProcessStopCause::Exited,
            ProcessObservation::Running => {}
            _ => break ProcessStopCause::ObservationLost,
        }
        if pipes.overflow.load(Ordering::Acquire) {
            break ProcessStopCause::OutputLimit;
        }
        if pipes.failed.load(Ordering::Acquire) {
            break ProcessStopCause::IoFailure;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    if stop_cause == ProcessStopCause::ObservationLost {
        return Err(ProcessError::unknown("process_identity_observation_lost"));
    }
    if group_has_live_processes(identity.process_group_id)? {
        signal_group(&identity, Signal::TERM)?;
        wait_group(&identity, grace)?;
        if group_has_live_processes(identity.process_group_id)? {
            signal_group(&identity, Signal::KILL)?;
            wait_group(&identity, grace)?;
        }
    }
    if group_has_live_processes(identity.process_group_id)? {
        return Err(ProcessError::unknown("process_group_survived_escalation"));
    }
    // The root has stopped and its unreaped PID still pins group ownership.
    if inspect(&identity) != ProcessObservation::Exited {
        return Err(ProcessError::unknown("leader_exit_not_observed"));
    }
    let status = owned
        .child
        .wait()
        .map_err(|_| ProcessError::unknown("leader_reap_failed"))?;
    owned.reaped = true;
    let (stdout, stderr, stdin_delivered) = pipes.finish(grace)?;
    let stop_cause = if stdout.truncated || stderr.truncated {
        ProcessStopCause::OutputLimit
    } else if !stdin_delivered && stop_cause == ProcessStopCause::Exited {
        ProcessStopCause::IoFailure
    } else {
        stop_cause
    };
    Ok(ProcessReceipt {
        operation_id: permit.operation_id().to_owned(),
        request_digest: permit.request_digest().clone(),
        identity,
        profile: request.isolation,
        exit_code: status.code(),
        termination: Termination::Confirmed,
        teardown_scope: match request.isolation {
            IsolationProfile::Restricted => TeardownScope::IsolatedPidNamespace,
            IsolationProfile::ControlledFixture => TeardownScope::OwnedProcessGroup,
        },
        stop_cause,
        stdout,
        stderr,
        stdin_delivered,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        leader_peak_rss_bytes,
    })
}

fn wait_group(identity: &ProcessIdentity, duration: Duration) -> Result<(), ProcessError> {
    let deadline = Instant::now() + duration;
    while group_has_live_processes(identity.process_group_id)? && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

fn signal_group(identity: &ProcessIdentity, signal: Signal) -> Result<(), ProcessError> {
    if !matches!(
        inspect(identity),
        ProcessObservation::Running | ProcessObservation::Exited
    ) || identity.process_group_id != identity.pid
        || identity.pid <= 1
    {
        return Err(ProcessError::unknown("signal_identity_changed"));
    }
    signal_group_id(identity.process_group_id, signal)
}

fn signal_owned_group(child: &Child, signal: Signal) -> Result<(), ProcessError> {
    // Only a live owned Child reaches this path, so its unreaped PID cannot be
    // reused. This cleanup path works even when /proc observation is unavailable.
    signal_group_id(child.id(), signal)
}

fn signal_group_id(group: u32, signal: Signal) -> Result<(), ProcessError> {
    if group <= 1 {
        return Err(ProcessError::unknown("invalid_process_group"));
    }
    let raw = i32::try_from(group).map_err(|_| ProcessError::unknown("invalid_process_group"))?;
    let pid = Pid::from_raw(raw).ok_or_else(|| ProcessError::unknown("invalid_process_group"))?;
    match kill_process_group(pid, signal) {
        Ok(()) => Ok(()),
        Err(error) if error == rustix::io::Errno::SRCH => Ok(()),
        Err(_) => Err(ProcessError::unknown("group_signal_denied")),
    }
}

fn identity(pid: u32) -> Result<ProcessIdentity, ProcessError> {
    let stat = stat(pid).map_err(|_| ProcessError::unknown("process_stat_unavailable"))?;
    let boot_id = fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .map_err(|_| ProcessError::unknown("boot_identity_unavailable"))?;
    let boot_id = boot_id.trim().to_owned();
    if boot_id.len() != 36 || !boot_id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err(ProcessError::unknown("boot_identity_invalid"));
    }
    Ok(ProcessIdentity {
        pid,
        process_group_id: stat.group,
        start_ticks: stat.start_ticks,
        boot_id,
        pid_namespace: current_pid_namespace()
            .map_err(|_| ProcessError::unknown("pid_namespace_unavailable"))?,
    })
}

pub(crate) fn inspect(identity: &ProcessIdentity) -> ProcessObservation {
    match current_pid_namespace() {
        Ok(namespace) if namespace == identity.pid_namespace => {}
        Ok(_) => return ProcessObservation::IdentityChanged,
        Err(_) => return ProcessObservation::Unknown,
    }
    match fs::read_to_string("/proc/sys/kernel/random/boot_id") {
        Ok(boot) if boot.trim() == identity.boot_id => {}
        Ok(_) => return ProcessObservation::IdentityChanged,
        Err(_) => return ProcessObservation::Unknown,
    }
    match stat(identity.pid) {
        Ok(stat)
            if stat.start_ticks != identity.start_ticks
                || stat.group != identity.process_group_id =>
        {
            ProcessObservation::IdentityChanged
        }
        Ok(stat) if matches!(stat.state, 'Z' | 'X') => ProcessObservation::Exited,
        Ok(_) => ProcessObservation::Running,
        Err(error) if error.kind() == io::ErrorKind::NotFound => ProcessObservation::Absent,
        Err(_) => ProcessObservation::Unknown,
    }
}

fn current_pid_namespace() -> io::Result<u64> {
    let link = fs::read_link("/proc/self/ns/pid")?;
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid_pid_namespace");
    let inode = link
        .to_str()
        .and_then(|value| value.strip_prefix("pid:["))
        .and_then(|value| value.strip_suffix(']'))
        .ok_or_else(invalid)?;
    let inode = inode.parse::<u64>().map_err(|_| invalid())?;
    if inode == 0 {
        return Err(invalid());
    }
    Ok(inode)
}

fn stat(pid: u32) -> io::Result<Stat> {
    parse_stat(&fs::read(format!("/proc/{pid}/stat"))?)
}

fn parse_stat(bytes: &[u8]) -> io::Result<Stat> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid_proc_stat");
    // Linux comm is an arbitrary byte string and may contain ')', spaces or
    // newlines. Only the ASCII numeric/state fields after its last ')' are
    // interpreted. An invalid suffix remains an incomplete observation.
    let split = bytes
        .iter()
        .rposition(|&byte| byte == b')')
        .ok_or_else(invalid)?;
    if !bytes[..split].windows(2).any(|pair| pair == b" (") {
        return Err(invalid());
    }
    let suffix = bytes.get(split + 1..).ok_or_else(invalid)?;
    if !suffix.starts_with(b" ") {
        return Err(invalid());
    }
    let text = std::str::from_utf8(suffix).map_err(|_| invalid())?;
    if !text.is_ascii() {
        return Err(invalid());
    }
    let parts: Vec<&str> = text.split_ascii_whitespace().collect();
    let state = parts.first().ok_or_else(invalid)?.as_bytes();
    if state.len() != 1 || !state[0].is_ascii_alphabetic() {
        return Err(invalid());
    }
    Ok(Stat {
        state: char::from(state[0]),
        group: parts
            .get(2)
            .ok_or_else(invalid)?
            .parse()
            .map_err(|_| invalid())?,
        start_ticks: parts
            .get(19)
            .ok_or_else(invalid)?
            .parse()
            .map_err(|_| invalid())?,
    })
}

pub(crate) fn inspect_tree(
    identity: &ProcessIdentity,
    profile: IsolationProfile,
) -> ProcessTreeObservation {
    if identity.pid <= 1 || identity.process_group_id != identity.pid {
        return ProcessTreeObservation::Unknown;
    }
    match inspect(identity) {
        ProcessObservation::IdentityChanged => ProcessTreeObservation::IdentityChanged,
        ProcessObservation::Running => ProcessTreeObservation::Running,
        ProcessObservation::Unknown => ProcessTreeObservation::Unknown,
        ProcessObservation::Exited | ProcessObservation::Absent => {
            match group_has_live_processes(identity.process_group_id) {
                Ok(true) => ProcessTreeObservation::Running,
                Ok(false) if profile == IsolationProfile::ControlledFixture => {
                    ProcessTreeObservation::Stopped
                }
                // The outer bubblewrap identity alone does not pin the inner
                // PID namespace after a crash. Do not turn its absence into
                // a security teardown attestation without an independent handle.
                _ => ProcessTreeObservation::Unknown,
            }
        }
    }
}

fn group_has_live_processes(group: u32) -> Result<bool, ProcessError> {
    let entries = fs::read_dir("/proc")
        .map_err(|_| ProcessError::unknown("process_inventory_unavailable"))?;
    for entry in entries {
        let entry = entry.map_err(|_| ProcessError::unknown("process_inventory_incomplete"))?;
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|text| text.parse::<u32>().ok())
        else {
            continue;
        };
        match stat(pid) {
            Ok(stat) if stat.group == group && !matches!(stat.state, 'Z' | 'X') => return Ok(true),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(ProcessError::unknown("process_inventory_incomplete")),
        }
    }
    Ok(false)
}

fn peak_rss(pid: u32) -> u64 {
    fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                line.strip_prefix("VmHWM:")
                    .and_then(|value| value.split_whitespace().next())
                    .and_then(|value| value.parse::<u64>().ok())
            })
        })
        .and_then(|value| value.checked_mul(1024))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_parser_ignores_non_utf8_comm_and_embedded_delimiters() {
        let mut bytes = b"27 (probe ) \xff\n tricky) S 1 27".to_vec();
        for _ in 0..16 {
            bytes.extend_from_slice(b" 0");
        }
        bytes.extend_from_slice(b" 412749 0 0\n");
        let parsed = parse_stat(&bytes).unwrap();
        assert_eq!(parsed.state, 'S');
        assert_eq!(parsed.group, 27);
        assert_eq!(parsed.start_ticks, 412749);
        assert!(parse_stat(b"27 (invalid) S 1 27").is_err());
        bytes.push(0xff);
        assert!(parse_stat(&bytes).is_err());
    }

    #[test]
    fn error_path_guard_kills_and_reaps_owned_leader_without_inventory() {
        let mut command = std::process::Command::new("/usr/bin/sleep");
        command.arg("30").process_group(0);
        let child = command.spawn().unwrap();
        let actual = identity(child.id()).unwrap();
        drop(ChildCleanup {
            child,
            reaped: false,
        });
        assert_eq!(inspect(&actual), ProcessObservation::Absent);
    }
}
