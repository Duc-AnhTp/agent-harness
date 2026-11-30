# Architecture-first refactor — Rust Agent Harness v0.2.1

**Input:** independent-review repair candidate (schema v8). **Scope:** codebase boundaries and engineering governance; no new product features. **Status:** structural refactor candidate, pending Rust compiler and full behavioral validation. Production and Round 2 remain blocked.

## What changed

- `StateStore` no longer declares 17 methods. `RunReader` (6), `RunRegistrationStore` (1), `BuilderStore` (4), `VerificationStore` (5), `RetryStore` (1) preserve the old contracts. The two fresh-run coordinators use `StateStore` as a method-free composition of the first four capabilities. Retry is separate. Permit minting uses its corresponding stage store rather than the composition. CLI status and integration tests import the capability traits actually used.
- `NativeJournal` is split into `NativeDispatchJournal` (2), `NativeOperationReader` (2), `NativeObservationWriter` (1), and `ContinuationStore` (2). The durable permit still comes from the same committed claim; no new authority path.
- `NativeStages` becomes `NativeBuilderStage`, `NativeCheckerStage`, `ProcessReceiptCodec` (two methods each). Existing fixture implementation satisfies these interfaces; this is not new sandbox or live checker independence evidence.
- `NativeExecutionDriver` owns private process supervisor, dispatch, observations, receipt codec and checkpoint dependencies. `NativeRunExecutor` retains the workflow use case. `execute`, `complete`, `quarantine` retain claim/spawn/receipt/effect/usage ordering. No workflow acceptance method in the driver.
- `ProcessSupervisor` (capability/start) is separate from `ProcessInventory` (inspect/inspect_tree). `NativeInventoryReader` has only read and inventory dependencies. `NativeReconciler` composes that reader with evidence writing/hashing. CLI status uses the reader, not a mutation service. Opening a store can still migrate on startup as documented; this is application-level CQS, not a guarantee of an entirely read-only CLI/database connection.
- Existing Linux process identity type and canonical text encoder/decoder share `native_process/identity.rs`. Retains v1 receipt identity format and adds a roundtrip assertion. Keeps Linux-specific debt explicit; no guessed multi-platform identity type or new OS capabilities.
- SQLite `mod.rs` retains store composition, bounded admission and primitive guards; `connection.rs`, `schema.rs`, `policy.rs`, `journal.rs`, `projection.rs` own the moved code. Existing transaction owners and SQL statements are preserved.
- Eight Rust source modules added; no crate, dependency, migration or product feature added. Existing 8 migrations, all Cargo manifests, Cargo.lock and toolchain pin retained byte-for-byte. No deletion of historical receipts. New internal trait imports/implementations and struct composition require updating Rust callers; this is not a new stable public Rust API guarantee.

## Engineering governance

The canonical [engineering principles](ENGINEERING_PRINCIPLES.md) covers all 11 requested principles, real module ownership, non-goals, exceptions, development workflow and reviewer checklist. AGENTS/CLAUDE link to that source. ADR 040 records decisions and compatibility. The guard `scripts/check_code_boundaries.py` checks 14 capability ports and the key CQS/SRP boundaries. `scripts/test_code_boundaries.py` adds 14 cases (current valid composition and 13 negative cases). CI and the independent oracle bind the canonical rules document into the source fingerprint. Guard is textual and conservative; it does not prove semantic purity, compliance with subjective principles or absence of vulnerabilities.

## Structural evidence

Input archive: all 8,419 manifest entries checked before changes. `source-preservation.json` in `.audit/architecture-refactor/` records 71 passing structural comparisons, including unchanged transaction wiring, moved SQLite functions, original stage/supervisor implementations, known dependency rewiring and immutable inputs. Comparisons are exact or explicitly whitespace/visibility-normalized. They are not behavioral equivalence proofs. The original 63 Rust source files remain present; 8 new modules make 71. `native_run.rs`: 541 to 303 physical lines, with driver/stage responsibility separated. SQLite facade: 440 to 129 lines (counts may include comments and blank lines). Review retained the original tests and updated only imports/composition plus the identity roundtrip assertion. Historical evidence still pertains to its old source.

## Remaining obligations

- Build with pinned Rust/Cargo, format, Clippy `-D warnings`, all Rust tests; rerun independent review probes and 32 actual native fault cases after fixing any compile or integration failures. Do not certify on textual evidence alone.
- Run same-workload paired regression benchmark, preserve every trial, threshold <=3%; previous compiled regression failed and no measurement of new binary exists.
- Remaining architectural debt deliberately not expanded here: native process identity and teardown semantics still Linux-specific, controller transport/auth/framing still co-located, protocol strategy still closed over fixed supported engines, and native fixture implementation is a single concrete adapter satisfying the separate stage ports. `StateStore` retains a composed 16-method capability surface for orchestrators, not for narrow callers; no extra wrappers added. Further splitting depends on compiled evidence and actual new use cases.
- Sandbox, live Codex, generic claimed-unknown reconciliation, continuation, controller transport, Windows/macOS, remote CI and production remain unverified/incomplete per prior work items; no hard cap removed. 

## Rollback and verification

Use exact input ZIP or apply/revert the source patch on an unchanged baseline. No migration downgrade is necessary. Do not discard durable evidence or alter database history. All gate commands, exit codes and source SHA are in `.audit/architecture-refactor/final-ci/results.json`.


## Actual verification result

`python scripts/ci.py --output-dir .audit/architecture-refactor/final-ci --with-supply-chain --offline` returned 1: **20 passed / 8 unavailable / 0 failed**. All 226 executed unittest cases passed (212 previously available + 14 architecture boundary cases), including 22 manifest architecture tests, 15 SQLite v8 lifecycle tests and 6 guardian component tests. Source fingerprint before and after matched `d51f48aa50ab5540b12a8304b97d764567c3c598afc8501be3c20c2157ede617`. The 8 unavailable gates were build, format, Clippy, Rust tests, contract CLI, engine catalog, third-party notices and cargo-deny. No new release binary, full native fixture/fault matrix, remote CI, live capability, fresh advisory or performance result.

Conclusion: candidate ready for compiled verification, not a verified baseline. Gate and test counts do not demonstrate all 11 principles semantically.
