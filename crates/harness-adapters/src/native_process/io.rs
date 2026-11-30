//! Pipe readers always drain, but retain at most the configured byte ceiling.
//! Their result channels contain one bounded item per pipe, never an unbounded
//! event queue. An escaped fixture retaining a pipe produces Unknown.

use super::digest_from_hash;
use harness_application::native_process::{ProcessError, ProcessOutput};
use sha2::{Digest as _, Sha256};
use std::io::{Read, Write};
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

pub(crate) struct Pipes {
    stdout: mpsc::Receiver<Result<ProcessOutput, ProcessError>>,
    stderr: mpsc::Receiver<Result<ProcessOutput, ProcessError>>,
    stdin: mpsc::Receiver<bool>,
    pub overflow: Arc<AtomicBool>,
    pub failed: Arc<AtomicBool>,
}

impl Pipes {
    pub fn start(
        child: &mut Child,
        stdin: Vec<u8>,
        stdout_limit: usize,
        stderr_limit: usize,
    ) -> Result<Self, ProcessError> {
        let overflow = Arc::new(AtomicBool::new(false));
        let failed = Arc::new(AtomicBool::new(false));
        let stdout = reader(
            child
                .stdout
                .take()
                .ok_or_else(|| ProcessError::unknown("stdout_pipe_missing"))?,
            stdout_limit,
            overflow.clone(),
            failed.clone(),
        )?;
        let stderr = reader(
            child
                .stderr
                .take()
                .ok_or_else(|| ProcessError::unknown("stderr_pipe_missing"))?,
            stderr_limit,
            overflow.clone(),
            failed.clone(),
        )?;
        let mut pipe = child
            .stdin
            .take()
            .ok_or_else(|| ProcessError::unknown("stdin_pipe_missing"))?;
        let (tx, input) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("native-stdin".into())
            .spawn(move || {
                let delivered = pipe.write_all(&stdin).is_ok();
                drop(pipe);
                let _ = tx.send(delivered);
            })
            .map_err(|_| ProcessError::unknown("stdin_worker_unavailable"))?;
        Ok(Self {
            stdout,
            stderr,
            stdin: input,
            overflow,
            failed,
        })
    }

    pub fn finish(
        self,
        grace: Duration,
    ) -> Result<(ProcessOutput, ProcessOutput, bool), ProcessError> {
        let deadline = Instant::now() + grace;
        let stdout = self
            .stdout
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| ProcessError::unknown("stdout_not_closed_after_teardown"))??;
        let stderr = self
            .stderr
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| ProcessError::unknown("stderr_not_closed_after_teardown"))??;
        let stdin = self
            .stdin
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| ProcessError::unknown("stdin_not_closed_after_teardown"))?;
        Ok((stdout, stderr, stdin))
    }
}

fn reader(
    mut pipe: impl Read + Send + 'static,
    limit: usize,
    overflow: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
) -> Result<mpsc::Receiver<Result<ProcessOutput, ProcessError>>, ProcessError> {
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("native-output".into())
        .spawn(move || {
            let result = drain(&mut pipe, limit, &overflow);
            if result.is_err() {
                failed.store(true, Ordering::Release);
            }
            let _ = tx.send(result);
        })
        .map_err(|_| ProcessError::unknown("output_worker_unavailable"))?;
    Ok(rx)
}

fn drain(
    pipe: &mut impl Read,
    limit: usize,
    overflow: &AtomicBool,
) -> Result<ProcessOutput, ProcessError> {
    let mut bytes = Vec::with_capacity(limit.min(65_536));
    let mut total_bytes = 0_u64;
    let mut hash = Sha256::new();
    let mut buffer = [0_u8; 8192];
    loop {
        let count = match pipe.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(ProcessError::unknown("output_pipe_read_failed")),
        };
        total_bytes = total_bytes
            .checked_add(count as u64)
            .ok_or_else(|| ProcessError::unknown("output_counter_overflow"))?;
        hash.update(&buffer[..count]);
        let keep = count.min(limit.saturating_sub(bytes.len()));
        bytes.extend_from_slice(&buffer[..keep]);
        if total_bytes > limit as u64 {
            overflow.store(true, Ordering::Release);
        }
    }
    Ok(ProcessOutput {
        truncated: total_bytes > limit as u64,
        bytes,
        total_bytes,
        sha256: digest_from_hash(hash)?,
    })
}
