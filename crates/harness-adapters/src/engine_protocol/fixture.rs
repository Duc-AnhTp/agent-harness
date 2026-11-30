use super::{protocol_failure, EngineKind, StreamDecoder};
use harness_application::execution::{
    BoxFuture, CancellationSignal, CompletionStatus, EngineRunner, ExecutionEvent,
    ExecutionOutcome, ExecutionRequest, ExecutionSession, Termination,
};
use harness_domain::{EffectCertainty, Failure, FailureCause};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

/// Runtime implementation of the neutral cancellation port. watch preserves a
/// cancellation requested before the waiter subscribes, avoiding lost wakeups.
pub struct WatchCancellation {
    state: watch::Sender<bool>,
}

impl Default for WatchCancellation {
    fn default() -> Self {
        Self::new()
    }
}

impl WatchCancellation {
    pub fn new() -> Self {
        let (state, _) = watch::channel(false);
        Self { state }
    }
}

impl CancellationSignal for WatchCancellation {
    fn request_cancel(&self) {
        self.state.send_replace(true);
    }

    fn is_cancelled(&self) -> bool {
        *self.state.borrow()
    }

    fn cancelled(&self) -> BoxFuture<'_, ()> {
        let mut receiver = self.state.subscribe();
        Box::pin(async move {
            loop {
                if *receiver.borrow_and_update() {
                    return;
                }
                if receiver.changed().await.is_err() {
                    return;
                }
            }
        })
    }
}

#[derive(Clone, Debug)]
pub enum FixtureFrame {
    Stdout(String),
    Stderr(String),
    Delay(Duration),
}

#[derive(Clone, Debug)]
pub struct FixtureScript {
    pub frames: Vec<FixtureFrame>,
    pub exit_code: Option<i32>,
    pub termination: Termination,
    pub channel_capacity: usize,
}

impl FixtureScript {
    pub fn stdout(text: &str) -> Self {
        Self {
            frames: text
                .lines()
                .map(|line| FixtureFrame::Stdout(line.into()))
                .collect(),
            exit_code: Some(0),
            termination: Termination::Confirmed,
            channel_capacity: 8,
        }
    }
}

/// Explicit simulation. This implements asynchronous queue/control semantics;
/// it does not implement any provider launch, live probe, sandbox or OS process.
pub struct FixtureEngine {
    kind: EngineKind,
    script: FixtureScript,
    active: Arc<AtomicUsize>,
}

impl FixtureEngine {
    pub fn new(kind: EngineKind, script: FixtureScript) -> Self {
        Self {
            kind,
            script,
            active: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn active_producers(&self) -> usize {
        self.active.load(Ordering::Acquire)
    }
}

impl EngineRunner for FixtureEngine {
    fn start(
        &self,
        permit: harness_application::execution::DispatchPermit,
    ) -> BoxFuture<'_, Result<Box<dyn ExecutionSession>, Failure>> {
        Box::pin(async move {
            if permit.boundary() != harness_application::authorization::ExecutionBoundary::Synthetic
            {
                return Err(Failure::new(
                    FailureCause::Policy,
                    EffectCertainty::NoEffect,
                    "fixture engine requires synthetic boundary",
                ));
            }
            self.start_fixture(permit.into_request()).await
        })
    }
}
impl FixtureEngine {
    /// Offline-only conformance fixture: no process, credentials or workspace IO.
    pub fn start_fixture(
        &self,
        request: ExecutionRequest,
    ) -> BoxFuture<'_, Result<Box<dyn ExecutionSession>, Failure>> {
        Box::pin(async move {
            request.validate()?;
            if request.selection.engine_id.as_str() != self.kind.id() {
                return Err(Failure::new(
                    FailureCause::Policy,
                    EffectCertainty::NoEffect,
                    "fixture engine does not match assigned engine",
                ));
            }
            if !(1..=1024).contains(&self.script.channel_capacity) {
                return Err(Failure::new(
                    FailureCause::Protocol,
                    EffectCertainty::NoEffect,
                    "event queue capacity must be between one and 1024",
                ));
            }
            let mut decoder = StreamDecoder::new(self.kind, request.scope.attempt_id().as_str(), 0);
            if let Some(session) = &request.resume {
                decoder.expect_session(&session.id)?;
            }
            let (sender, receiver) = mpsc::channel(self.script.channel_capacity);
            let (completion_sender, completion_receiver) = oneshot::channel();
            let script = self.script.clone();
            let cancellation = Arc::clone(&request.cancellation);
            let task_cancellation = Arc::clone(&cancellation);
            let deadline = tokio::time::Instant::from_std(request.deadline);
            let guard = ProducerGuard::new(Arc::clone(&self.active));
            let task = tokio::spawn(async move {
                let stop = {
                    let producer = async {
                        for frame in script.frames {
                            let events = match frame {
                                FixtureFrame::Stdout(line) => decoder.stdout_line(&line)?,
                                FixtureFrame::Stderr(line) => decoder.stderr_line(&line)?,
                                FixtureFrame::Delay(duration) => {
                                    tokio::time::sleep(duration).await;
                                    Vec::new()
                                }
                            };
                            for event in events {
                                sender
                                    .send(event)
                                    .await
                                    .map_err(|_| protocol_failure("event consumer disconnected"))?;
                            }
                        }
                        Ok::<(), Failure>(())
                    };
                    tokio::select! {
                        biased;
                        _ = task_cancellation.cancelled() => Some(CompletionStatus::Cancelled),
                        _ = tokio::time::sleep_until(deadline) => Some(CompletionStatus::TimedOut),
                        result = producer => {
                            // A parse error remains sticky inside the decoder.
                            // A disconnected consumer is an explicit failure too.
                            if result.is_err() { decoder.protocol_error = true; }
                            None
                        }
                    }
                };
                let outcome = if let Some(status) = stop {
                    ExecutionOutcome {
                        status,
                        exit_code: None,
                        termination: Termination::Confirmed,
                        failure: Some(Failure::new(
                            if status == CompletionStatus::TimedOut {
                                FailureCause::Timeout
                            } else {
                                FailureCause::Cancelled
                            },
                            EffectCertainty::NoEffect,
                            "synthetic producer stopped; no operating-system process was started",
                        )),
                    }
                } else {
                    decoder.finish(script.exit_code, script.termination)
                };
                // Close data first; next_event drains it before exposing Terminal.
                drop(sender);
                drop(guard);
                let _ = completion_sender.send(outcome);
            });
            Ok(Box::new(FixtureSession {
                receiver,
                completion: Some(completion_receiver),
                task: Some(task),
                cancellation,
                terminal: None,
                terminal_emitted: false,
            }) as Box<dyn ExecutionSession>)
        })
    }
}

struct FixtureSession {
    receiver: mpsc::Receiver<ExecutionEvent>,
    completion: Option<oneshot::Receiver<ExecutionOutcome>>,
    task: Option<JoinHandle<()>>,
    cancellation: Arc<dyn CancellationSignal>,
    terminal: Option<ExecutionOutcome>,
    terminal_emitted: bool,
}

impl ExecutionSession for FixtureSession {
    fn next_event(&mut self) -> BoxFuture<'_, Result<Option<ExecutionEvent>, Failure>> {
        Box::pin(async move {
            if self.terminal_emitted {
                return Ok(None);
            }
            if self.terminal.is_none() {
                if let Some(event) = self.receiver.recv().await {
                    return Ok(Some(event));
                }
                let completion = self
                    .completion
                    .as_mut()
                    .ok_or_else(|| protocol_failure("execution completion was already consumed"))?;
                // Borrow the receiver across await. Cancelling next_event must
                // not consume the only acknowledgement and lose the outcome.
                let outcome = completion.await.unwrap_or_else(|_| unconfirmed_outcome());
                self.completion = None;
                self.terminal = Some(outcome);
            }
            if let Some(task) = self.task.as_mut() {
                let result = task.await;
                self.task = None;
                if result.is_err() {
                    self.terminal = Some(unconfirmed_outcome());
                }
            }
            self.terminal_emitted = true;
            let outcome = self
                .terminal
                .clone()
                .ok_or_else(|| protocol_failure("terminal outcome is missing"))?;
            Ok(Some(ExecutionEvent::Terminal(outcome)))
        })
    }

    fn request_cancel(&self) {
        self.cancellation.request_cancel();
    }

    fn finish(mut self: Box<Self>) -> BoxFuture<'static, Result<ExecutionOutcome, Failure>> {
        Box::pin(async move {
            if self.terminal_emitted {
                if let Some(outcome) = &self.terminal {
                    return Ok(outcome.clone());
                }
            }
            while let Some(event) = self.next_event().await? {
                if let ExecutionEvent::Terminal(outcome) = event {
                    return Ok(outcome);
                }
            }
            Err(protocol_failure(
                "execution stream ended without termination",
            ))
        })
    }
}

impl Drop for FixtureSession {
    fn drop(&mut self) {
        if !self.terminal_emitted {
            self.cancellation.request_cancel();
        }
    }
}

fn unconfirmed_outcome() -> ExecutionOutcome {
    ExecutionOutcome {
        status: CompletionStatus::Failed,
        exit_code: None,
        termination: Termination::Unknown,
        failure: Some(Failure::new(
            FailureCause::Infrastructure,
            EffectCertainty::Unknown,
            "producer stopped without a confirmed terminal outcome",
        )),
    }
}

struct ProducerGuard(Arc<AtomicUsize>);

impl ProducerGuard {
    fn new(active: Arc<AtomicUsize>) -> Self {
        active.fetch_add(1, Ordering::AcqRel);
        Self(active)
    }
}

impl Drop for ProducerGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}
