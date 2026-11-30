use super::protocol_failure;
pub use harness_application::accounting::{AccountingScope, UsageDelta};
use harness_application::execution::{UsageMode, UsageSample};
use harness_domain::Failure;
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
struct SessionCounters {
    mode: UsageMode,
    input: Option<u64>,
    output: Option<u64>,
}

/// Pure in-memory normalization. The owning service must persist checkpoints,
/// stable event identities and budget settlements in its state transaction.
/// This helper never claims to be a durable ledger or a billing API.
#[derive(Clone, Debug, Default)]
pub struct UsageLedger {
    sessions: BTreeMap<(AccountingScope, String, u64), SessionCounters>,
    seen: BTreeMap<(AccountingScope, String, u64, String), UsageSample>,
}

impl UsageLedger {
    /// Only use for a newly-created session whose counters start at zero.
    pub fn register_fresh(
        &mut self,
        scope: &AccountingScope,
        session_id: impl Into<String>,
        epoch: u64,
        mode: UsageMode,
    ) -> Result<(), Failure> {
        self.restore_baseline(scope, session_id, epoch, mode, Some(0), Some(0))
    }

    /// A resumed session must use its persisted baseline. Unknown baselines are
    /// preserved; the next cumulative total cannot silently be charged from zero.
    pub fn restore_baseline(
        &mut self,
        scope: &AccountingScope,
        session_id: impl Into<String>,
        epoch: u64,
        mode: UsageMode,
        input: Option<u64>,
        output: Option<u64>,
    ) -> Result<(), Failure> {
        let session_id = session_id.into();
        if session_id.is_empty() || session_id.len() > 256 {
            return Err(protocol_failure("invalid accounting session identifier"));
        }
        let key = (scope.clone(), session_id, epoch);
        if self.sessions.contains_key(&key) {
            return Err(protocol_failure("accounting baseline already exists"));
        }
        self.sessions.insert(
            key,
            SessionCounters {
                mode,
                input,
                output,
            },
        );
        Ok(())
    }

    /// Validate the whole record before mutation. A rejected record cannot move
    /// one counter or consume its deduplication identity and poison a retry.
    pub fn apply(
        &mut self,
        scope: &AccountingScope,
        sample: &UsageSample,
    ) -> Result<UsageDelta, Failure> {
        if sample.event_key.is_empty() || sample.event_key.len() > 512 {
            return Err(protocol_failure("invalid accounting event identifier"));
        }
        let event_key = (
            scope.clone(),
            sample.session_id.clone(),
            sample.epoch,
            sample.event_key.clone(),
        );
        if let Some(previous) = self.seen.get(&event_key) {
            if previous != sample {
                return Err(protocol_failure(
                    "replayed accounting identity changed payload",
                ));
            }
            return Ok(UsageDelta {
                input_tokens: Some(0),
                output_tokens: Some(0),
                duplicate: true,
            });
        }
        if self.seen.len() >= 16_384 {
            return Err(protocol_failure("accounting checkpoint window exhausted"));
        }
        let key = (scope.clone(), sample.session_id.clone(), sample.epoch);
        let previous = self
            .sessions
            .get(&key)
            .ok_or_else(|| protocol_failure("accounting session has no trusted baseline"))?;
        if previous.mode != sample.mode {
            return Err(protocol_failure(
                "cannot mix cumulative and delta usage in one epoch",
            ));
        }
        let delta = match sample.mode {
            UsageMode::TurnDelta => UsageDelta {
                input_tokens: sample.input_tokens,
                output_tokens: sample.output_tokens,
                duplicate: false,
            },
            UsageMode::SessionCumulative => UsageDelta {
                input_tokens: cumulative_delta(previous.input, sample.input_tokens)?,
                output_tokens: cumulative_delta(previous.output, sample.output_tokens)?,
                duplicate: false,
            },
        };
        if sample.mode == UsageMode::SessionCumulative {
            self.sessions.insert(
                key,
                SessionCounters {
                    mode: sample.mode,
                    input: sample.input_tokens.or(previous.input),
                    output: sample.output_tokens.or(previous.output),
                },
            );
        }
        self.seen.insert(event_key, sample.clone());
        Ok(delta)
    }
}

pub(crate) fn cumulative_delta(
    previous: Option<u64>,
    current: Option<u64>,
) -> Result<Option<u64>, Failure> {
    match (previous, current) {
        (_, None) => Ok(None),
        (None, Some(_)) => Err(protocol_failure("cumulative usage baseline is unknown")),
        (Some(previous), Some(current)) => current
            .checked_sub(previous)
            .map(Some)
            .ok_or_else(|| protocol_failure("cumulative counter regressed; reconcile epoch")),
    }
}
