# Rust Agent Harness - Frozen candidate verifier refactor

**ADR 050 | Round 1 / Phase 4 | Architecture Foundation BLOCKED**

## 1. Input and scope

- Input archive `rust-agent-harness-native-evidence-refactor-candidate.zip`, SHA-256 `c2fed9ddefb74d9b1216d0336e9a06cef24ed95388cbb5d291646666273ff548`. Verified all 9,145 listed regular-file records before editing. Baseline source `7bccc6224898b01d09faba63a655b4ef43454218d5ccf3acae7ab360b9d66512` matches input receipt. Baseline CI was rerun with `--with-supply-chain --with-native`: 23 passed / 14 unavailable / 0 failed, 330 Python/SQLite test cases. Preserve the baseline and original failed historical evidence.
- No Rust/Cargo executables or locally cached pinned toolchain found; `static.rust-lang.org` resolution failed. Do not change the exact 1.100.0 pin or claim compiler evidence. This slice improves the independent Python oracle, not the uncompiled Rust runtime. Five crates, Rust, Cargo manifests/lock, guardian, eight migrations, rubric and native plan unchanged (113 protected file records verified).

## 2. Findings and correction

| ID | Finding / evidence | Change and principle |
|---|---|---|
| FS-01 | Replacing a regular file with a FIFO after `stat` caused the old reader to exceed the two-second controlled probe timeout. | `scan_candidate`: nonblocking/no-follow open; verify opened descriptor is the same regular single-link file; reject before reading. Fail Fast / POLA. |
| FS-02 | Replacing the root pathname after hashing returned an old byte observation, even though current `value.txt` contained `41\\n`. | Bind each opened directory to its metadata; check directory stamps on exit; recheck root pathname identity. CQS / correctness. |
| FS-03 | In-place, mode and nested-entry changes after hashing were not fully observed by the previous one-pass reader. | One additional bounded metadata-only scan, using the same walker, and compare all path/stamp records. No second byte hash. Regression injection exercises changes between and during scans. |
| FS-04 | Canonical manifest validation and filesystem IO shared one long function. | `candidate_manifest` pure validation; `scan_candidate` concrete traversal; `snapshot_bytes` composition and result. SoC / SRP / KISS. |
| FS-05 | Aggregate byte/file limits were enforced after reading a file. | Reject before opening the next file that exceeds a limit; preserve existing caps. Fail Fast. |

Source: `scripts/verify_native_run.py:189-318`, `scripts/test_native_snapshot.py`, `scripts/test_benchmark_cli.py` (existing gate entry point composes the two component suites). No new runtime dependency, crate, schema migration, generalized abstraction or extra mandatory gate. The CLI output shape is preserved, with an explicit additional limitation in the oracle report. The new scan stores bounded O(entries) metadata and repeats one O(entries) metadata walk on a successful byte match. It does not reread bytes. This is a correctness trade-off, not an asserted performance improvement.

The before/after fault probes use deterministic monkeypatch injection into the actual reader and real temporary files; the old FIFO subprocess is timed out by the probe. They do not prove that the trusted Builder performed these actions in production. See `.audit/foundation-snapshot/probes/before.json`, `after.json`, `snapshot_race.py` and `snapshot-tests-final.txt`. Both original defects reject on the new reader. All 11 new component tests pass on Linux. Non-Linux explicitly skips the new Linux-specific tests; no portability certification follows.

## 3. Historical fixture replay and current CI

`replay_history.py` copies all 20 stored v7 fixture databases (four ordinary cases and sixteen prior crash cases) and candidate trees into disposable directories, applies existing migration 0008 on the copies, and calls old and new oracle implementations against the same v8 data and current migration source. All 20/20 pass, with equal outcomes and reports apart from timestamp and the additional limitation text; copied DB bytes unchanged during verification. See `probes/history-replay.json` (including each result). Historical data is preserved byte-for-byte. This is oracle compatibility replay, not new Rust execution or the required 32-case native matrix.

Final command: `python -u scripts/ci.py --output-dir .audit/foundation-snapshot/final-ci --with-supply-chain --with-native`. Complete receipt: 23 passed, 14 unavailable, 0 failed of 37 requested; 23/35 mandatory foundation gates passed, plus two unavailable release-specific isolation/live gates. All 341 Python/SQLite cases in passed suites (330 baseline + 11 new); benchmark-oracles component suite 36/36. Source before/after `1cfacaf0d3aea212e9c780138497ad3d2976c9d7733b87e94d7fcaf322f8cc6e`. CI exit 1 as required for unavailable gates. All receipt log hashes/lengths validated through the scorer. Baseline and final receipts kept separately; see `.audit/foundation-snapshot/baseline-ci/results.json` and `final-ci/results.json`.

Unavailable: build, format, clippy, tests, contract, engines, third_party_notices, supply_chain, native fixture capability, native oracle negatives on a current binary, native fault matrix, native controller conformance, native isolation and native live capability. Historical compiled regression >3% is not resolved or remeasured.

## 4. Architecture evaluation

The rubric v1 JSON (33 indicators, 11 principles, 5 hard caps and mandatory gate policy) is unchanged. Current assessment carries forward only supported static findings/debts on unchanged Rust inputs and references current local evidence. The scorer recomputed interval [4.1364, 9.0455], official score null, 10 pass / 6 partial / 17 unverified. All six AD-01--AD-06 remain open; no invented score gain. The assessor is the implementation author performing a scoped cross-review, not an authorized independent reviewer. Blockers: compiled benchmark not passed, unverified indicators, missing mandatory gates, score threshold not met. No merge or production approval.

## 5. Limits and next checkpoint

Metadata rechecks detect the demonstrated races but cannot create an atomic filesystem snapshot or guarantee against a concurrently mutating filesystem or hostile device opens. The fixture still requires a frozen trusted candidate. The independent oracle remains fixture-scoped and does not prove security isolation, all external effects, live billing or correctness after adversarial full-state rewriting. No Rust build, remote CI, independent authorized approval or new native measurement is available. Do not treat component tests as substitutes for native tests or increase score by proxy.

Stop broad refactor accumulation until the exact toolchain can be restored on an authorized machine. Linux/WSL for Linux fixture tests is appropriate, not evidence of native Windows/macOS behavior. Run the existing CI entry point with fresh output directories, current Rust build/fmt/clippy/tests, full native 32-case fault matrix and pinned paired benchmark; fix actual failures, then close AD-01--06 using behavioral evidence and independent review. No Round 2 or release while blocked. Rollback source using exact input ZIP or reversed patch; preserve all receipts and migrations.
