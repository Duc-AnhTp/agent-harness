# Release closure: operator runbook (0.2.1 candidate)

> **Cập nhật ADR 057 — 30/11/2026.** Current schema is V9 (0001–0009), not V8. The historical 0001–0008 chain remains immutable. Execute only current binaries on disposable data; current oracle defaults V9, explicit V8 historical replay API is not a release gate. Use [Trusted Single-Step](TRUSTED_SINGLE_STEP.md) for approval warning and new targeted tests, and [PROJECT_HANDOVER](PROJECT_HANDOVER.md) for sequencing. No live activation or production release.

**State: BLOCKED.** This runbook is for a trusted, disposable development host,
not permission to run untrusted code, reuse credentials, push, merge or deploy.
The existing five crates, nine immutable migrations, architecture rubric v1,
foundation and production gates remain in force. Historical receipts are not
proof of the current binary. Do not promote a checkbox to acceptance.

## 1. Host and verified source

Use an authorized Linux host with a local filesystem; WSL2 with source under
its Linux filesystem is a practical development option on Windows, but is not
native Windows conformance or proof of restricted isolation. Do not store a
WAL database on a network share. Keep test workspaces separate from real
repositories and credentials. Python >=3.11 (tomllib), Git, Rustup, a linker and
C build tooling for bundled SQLite are required. The project pin is **1.100.0**;
install that exact version with rustfmt and Clippy. If it cannot be retrieved,
stop and retain the blocker rather than silently changing Cargo.lock or the pin.

Extract the delivered candidate to a new directory. For performance comparison,
extract the exact G0 archive `rust-agent-harness-native-e2e-g0-plan-and-ci-hardening.zip`
to a different directory. Its historical archive SHA-256 is
`559c659335ab34e973aa367d2a45655bc3b8dd6a1b41a30cdd94b7fc65ba2d68`.
Review the archived comparator provenance under `.audit/native-implementation/`.
Build both with the pinned compiler on the same host; a prior binary hash from
another host is not a requirement for reproducible compiler output. Record the
actual new executable identities and logs. Do not overwrite prior receipts.

From the candidate project root, after confirming the archive manifest and
trusted origin:

```bash
rustup toolchain install 1.100.0 --profile minimal --component rustfmt --component clippy
rustc --version
cargo --version
cargo install cargo-deny --version '=0.22.1' --locked
```

The following commands operate on disposable fixtures and preserve logs even
when a gate is unavailable. Run the core/native-fixture gate before progressing
to any release-only checks. Use one fresh run directory; do not automatically
rerun a failed benchmark or modify a test to get a passing result.

```bash
# Bash, project root, unique output (not an existing run directory).
set -o pipefail
RUN="$(mktemp -d "$PWD/.audit/host-release-XXXXXXXX")"
export CARGO_TARGET_DIR="$PWD/target/$(basename "$RUN")-foundation"
python3 scripts/ci.py --output-dir "$RUN/foundation" \
  --with-native-fixtures --with-supply-chain 2>&1 | tee "$RUN/foundation-console.txt"
rc=$?
printf "foundation exit=%s\n" "$rc" | tee "$RUN/foundation-exit.txt"
# Inspect foundation/results.json. Nonzero blocks; stop here if rc is nonzero.
```

This executes the existing 35 Linux foundation gates, including build, fmt,
Clippy, Rust tests, independent oracle negatives and the 32-case native fault
plan. The oracle gate now also includes the three real-CLI recovery tests below.
On failure, inspect the actual logs, reproduce the failure, make a small fix,
review it and use a new run directory after any source change. Never reuse an old
binary or change an unavailable gate to passed. The release profile is separate:

```bash
python3 scripts/ci.py --output-dir "$RUN/full-native" \
  --with-native --with-supply-chain --codex /absolute/path/to/codex
```
 The `--codex` probe only
runs version/help; it does not run live inference. Restricted isolation and live
execution must be implemented and independently proven before those gates can pass.
Do not bypass them. The current CLI explicitly reports `live_execution_enabled:false`.

## 2. Backup, restore and migration drill

`harness native backup` uses the SQLite online backup API. It backs up the DB,
not an entire workspace or a coherent cross-resource snapshot. A successful DB
backup alone is insufficient for run acceptance or permission to resume. Freeze
or quiesce the controller and execution plane before copying external artifacts.
For a controlled fixture on a host where the integration gate passes:

```bash
BINARY="${CARGO_TARGET_DIR:-$PWD/target}/debug/harness"
ROOT="$RUN/recovery-example"
"$BINARY" native fixture --root "$ROOT" --run recovery-example --scenario pass
"$BINARY" native backup --database "$ROOT/state.sqlite3" --output "$RUN/backup.sqlite3"
# Restore to a *new* database using the same validated snapshot operation.
"$BINARY" native backup --database "$RUN/backup.sqlite3" --output "$RUN/restored.sqlite3"
# Copy candidate bytes only after the trusted fixture has stopped and frozen.
cp -a "$ROOT/execution/candidate" "$RUN/restored-candidate"
python3 scripts/verify_native_run.py --database "$RUN/restored.sqlite3" \
  --candidate-root "$RUN/restored-candidate" --run recovery-example \
  --expect accepted --source-root "$PWD" --output "$RUN/restore-oracle.json"
"$BINARY" status --database "$RUN/restored.sqlite3" --run recovery-example
```

Always use a private destination that does not exist. Do not copy an active
SQLite main database alone, overwrite the source, or restore in place. Protect
DB snapshots and frozen candidates together; protect any retained Git base and
other independent evidence. WAL/SHM sidecar maintenance is not a business
mutation. If migration is needed, first take a validated backup, then run
`harness migrate --database /new/restored-copy.sqlite3` on the copy only, with
all relevant controllers stopped. Preserve the original until review completes.
Do not try to downgrade a schema by deleting migration records. Verify exact
migration digests, `integrity_check`, `foreign_key_check`, budget/accounting,
run projection, and actual frozen bytes; a missing candidate is not success.
A restored claimed/unknown operation remains unknown. Never spawn, retry, or
signal a process based solely on old restored PID or a previous owner epoch.
Use the supported reconciliation command only under current authority and with
verified process identity; operator intervention is required when proof is lost.

The new real-binary regression cases in `scripts/test_native_oracle.py` are:
- Four fixture outcomes preserved across backup and restore, with separately
  copied candidate and missing-candidate rejection.
- Existing destination, same-path source and corrupt-source rejection without
  overwriting or silently creating state.
- Schema v7 backup without upgrade, read-only status rejection, explicit v8
  migration of the restored copy, preservation of the original and digests.

Run via `native_oracle_negative` in CI. They are not counted as passed until a
current Cargo-identified executable runs them. The Python historical rehearsal
under `.audit/release-closure/` is component evidence only, not this gate.

## 3. Compiled performance, review and production boundary

Only after a current foundation run succeeds, perform the original paired
synthetic comparison with the same source and build profile. In Bash, set
`BASE` to the absolute G0 source root and retain the build invocations, JSON
Cargo artifact logs and actual binary SHA-256. Use separate target directories:

```bash
BASE=/absolute/path/to/g0/rust-agent-harness
CANDIDATE="$PWD"
BUILD="$CANDIDATE/target/$(basename "$RUN")-comparison"
set -e -o pipefail
export CARGO_TARGET_DIR="$BUILD/baseline"
(cd "$BASE" && cargo build --release --workspace --locked --message-format=json-render-diagnostics) \
  2>&1 | tee "$RUN/baseline-build.jsonl"
export CARGO_TARGET_DIR="$BUILD/candidate"
cargo build --release --workspace --locked --message-format=json-render-diagnostics \
  2>&1 | tee "$RUN/candidate-build.jsonl"
# Do not continue if either build failed. Inspect compiler-artifact paths.
sha256sum "$BUILD/baseline/release/harness" "$BUILD/candidate/release/harness" \
  | tee "$RUN/benchmark-binaries.sha256"
python3 scripts/benchmark_compare_cli.py \
  --baseline-root "$BASE" --baseline-binary "$BUILD/baseline/release/harness" \
  --candidate-root "$CANDIDATE" --candidate-binary "$BUILD/candidate/release/harness" \
  --baseline-note 'Exact G0 archive; both release binaries built on this host; see build logs' \
  --build-profile release --operations 200 --trials 6 --output "$RUN/benchmark.json"
python3 scripts/benchmark_native.py --binary "$BUILD/candidate/release/harness" \
  --output-dir "$RUN/native-measurement" --trials 4 --operations 8
```

Keep all 4,800 paired comparison samples and critical metrics. The maximum
allowed degradation remains 3% for each metric. RSS in the synthetic benchmark
is per-child high-water, not total concurrent memory or allocator footprint.
Native measurement is controlled fixture only and has no historical native
comparator; it cannot substitute for a representative production benchmark.
Profile verified bottlenecks before changing implementation.

Generate a rubric template for the exact final source using
`python3 scripts/check_architecture_rubric.py --template`. An authorized
reviewer must populate all 33 indicators with evidence, source-bound CI and
benchmark receipts, debt ownership/closure and rationale. Use
`python3 scripts/check_architecture_rubric.py --assessment PATH` to score it.
Do not change rubric anchors, weights, thresholds or caps. Score >=9.0 and each
principle >=8.5 are necessary, not sufficient. Obtain independent review and
same-commit protected remote CI (Linux/Windows/macOS) on the actual repository;
configuration in the ZIP is not a remote run. Native Windows/macOS execution
backends are not implemented; core portability does not prove native support.

## 4. Remaining implementation, not a command checklist

After the compiler baseline is green, close AD-01..06 with behavioral evidence.
Resolve IR process/ownership/reconciliation probes on the new binary and verify
runtime isolation on a capable host. Implement one Codex profile with scoped
credential transport and egress, strict versioned protocol, deadline/cancel,
terminal billing and usage reconciliation; do not enable `live` based on a
version probe. Complete continuation/session ownership and accounting transfer.
Only then add one bounded real repository workflow: explicit scope, disposable
snapshot, independent checker, deterministic tests, bounded repair, and patch
only delivery until separate push/merge authority exists. Test good and bad
changes, rejected/unknown cases, quota/auth errors, crash and cancellation,
secret isolation, and frozen-candidate tampering. Preserve the original native
plan and all production requirements. No production credentials or unsupervised
execution are authorized by this runbook.
