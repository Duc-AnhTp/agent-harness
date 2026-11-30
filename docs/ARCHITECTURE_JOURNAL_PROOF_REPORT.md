# Rust Agent Harness — Native Journal Proof Refactor

**ADR 051 | Round 1 / Phase 4 | Architecture Foundation BLOCKED**

## 1. Input and scope

Input: `rust-agent-harness-snapshot-verifier-refactor-candidate.zip`, SHA-256 `529561e9aac26e64190ab4e8128eb1adc68af706f241ec823779bf1bb9b9a291`. All 9,242 manifest records verified before editing. The last complete input CI receipt is retained; this round ran targeted baseline reproductions, not another full pre-edit CI. No repository history or remote worktree is available; review applies to the supplied snapshot. Rust/Cargo 1.100.0 unavailable, no locally cached compiler found, official Rust distribution DNS unavailable. Do not accumulate uncompiled Rust changes. All 110 protected inputs (Rust, Cargo, guardian, migration, rubric and native work plan) remain byte-identical. No new crate, dependency, schema, runtime abstraction or scoring policy.

## 2. Findings and changes

| ID | Reproduced defect | Correction |
|---|---|---|
| JP-01 | A copied accepted fixture with `running` observation event state forged to `exited` still verified. | `verify_observation_projection` reconstructs state at each event and compares recorded state. |
| JP-02 | A copied `crash-after-exit` fixture with projection changed to `running` still verified as incomplete. | Require final state to equal reconstructed state. |
| JP-03 | The same fixture with quarantine flag forged to 1 also verified. | Replay quarantine, known-identity reconciliation and monotonic teardown; compare final quarantine projection. |
| JP-04 | A copied accepted v8 fixture with changed migration digest verified when `source_root` omitted. | Source root defaults to oracle repository, all eight migration digests mandatory. Explicit override remains a trusted input. |
| JP-05 | Array event payload caused uncaught AttributeError. | Reject non-object events before domain processing, preserving structured failure receipt. |
| JP-06 | Old oracle CLI wrote its error JSON over the input database when `--output` equalled the database. | Preflight fresh output and reject candidate/database/sidecar overlap; use exclusive creation, do not report success on write failure. |

`verify_native_run.py` remains a read-only fixture-scoped independent oracle, separate from Rust authority. The new pure projection runs after existing receipt validation and uses one concrete lifecycle reconstruction. No generic state-machine framework. Existing terminal evidence, accounting, exact coverage and candidate-byte checks preserved. One existing mutation-test diagnostic is updated to the earlier, more precise rejection reason; its corruption and negative assertion remain. Two binary-dependent mutation tests added. `test_native_history.py` adds 13 component tests and is composed into the existing benchmark-oracles gate. ADR 051 and verification documentation describe the intentional output and migration-source contract changes. Successful report shape preserved. Existing output destinations are no longer accepted.

## 3. Evidence

Before/after probes: `probes/before.json`, `probes/after.json`, `probes/output-overwrite-before.json`, `probes/output-overwrite-after.json`. Four invalid histories accepted before, rejected after; array event raised before, structured rejection after. Database overwrite reproduced on a temporary DB only; new CLI leaves its bytes unchanged. `probes/history-tests.txt`: 13/13. `probes/benchmark-tests.txt`: 49/49 including the 36 previous cases. Positive and negative tests use actual SQLite and controlled test inputs; no real current Rust execution implied.

`probes/history-replay.json`: 20 historical v7 native fixture copies upgraded to v8 with current migration; old/new oracle results equivalent except timestamp/limitations, DB bytes unchanged. `probes/historical-mutation-replay-final.txt`: 28/28 (existing oracle suite plus two new mutations), using archived four-scenario fixtures rather than executing binary. First replay omitted builder effect-counter file and failed one test; original harness and failure retained, rerun copied the real archived builder tree without relaxing assertions. These are historical compatibility and mutation replays, not the current native oracle gate or 32-case fault matrix.

Final command: `python -u scripts/ci.py --output-dir .audit/foundation-journal-proof/final-ci-retry --with-supply-chain --with-native`. Receipt `final-ci-retry/results.json`: 23 passed, 14 unavailable, zero failed of 37 requested; 23/35 foundation gates. 354 actual unittest cases in passed suites (341 previous + 13 new). Source before/after `460d372bb5b346abb780f6be55aa80f9e78a0dc1e59b70a354e58e2a637c29da`. First foreground run stopped at maintenance_v5; incomplete receipt and console retained in `final-ci/` and `ci-console.txt`. Completed retry is separate. All current scored receipt/log hashes checked by scorer. Missing compiler, compiled contracts, supply chain, four native foundation gates, and two release capability gates remain explicit; no current binary or benchmark created.

## 4. Rubric and decision

Rubric v1 unchanged. Computed interval `[4.1364, 9.0455]` (not confidence interval); official score null, 10 pass / 6 partial / 17 unverified. Assessment uses unchanged Rust static evidence plus current component receipts. Author cross-review is not independent authorized approval. Existing AD-01 through AD-06 remain open. Blockers: compiled_benchmark_not_passed, unverified_indicators, mandatory_gates_not_passed, score_threshold_not_met. No architecture or production acceptance. Historical compiled regression above 3% is not remeasured.

## 5. Limits and next step

Reconstruction checks the fresh controlled fixture lifecycle, not a general resumed/retried/abandoned workflow or proof of real OS execution. Coherent malicious full-state rewriting is out of scope. Receipt destination checks prevent the reproduced overwrite and ordinary candidate/sidecar overlap; they do not guarantee containment under hostile concurrent parent-directory replacement. No external independent review, remote CI, sandbox or live-provider evidence. Exact compiler and dependency cache must be restored on an authorized Linux/WSL host before further broad runtime refactor: build, fmt, Clippy, Rust tests, 32 native cases, comparator benchmark, AD-01--06 closure and independent review. Avoid further tooling-only changes without concrete defects. Restore the input archive or reverse the source patch for rollback; retain all historical evidence.
