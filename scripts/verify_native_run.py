#!/usr/bin/env python3
"""Independent, read-only oracle for the controlled native file fixture.

This program deliberately imports no harness implementation. Its acceptance
rule is pinned here: value.txt must contain exactly b"42\\n", and a separate
native checker must have completed against those same frozen bytes. A valid
receipt establishes this local fixture's invariants, not live model execution,
security isolation, remote CI, or protection from an administrator rewriting
both the database and every artifact.
"""
from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import sqlite3
import stat
import sys
from typing import Any


CHECKER_SHA256 = "4f61d6d2d12c1e0eb8e20ddcbb88dbb4d05530da8c0c8fbcd5ae143bc0841a70"
VALUE_SHA256 = hashlib.sha256(b"42\n").hexdigest()
EMPTY_SHA256 = hashlib.sha256(b"").hexdigest()
MAX_FILE_BYTES = 2 * 1024 * 1024
MAX_TREE_BYTES = 32 * 1024 * 1024
MAX_ENTRIES = 8192
MAX_DEPTH = 64
MAX_FILES = 4096
MAX_JSON_BYTES = 4 * 1024 * 1024
HEX256 = re.compile(r"[0-9a-f]{64}\Z")
GIT_OID = re.compile(r"(?:[0-9a-f]{40}|[0-9a-f]{64})\Z")
IDENTITY = re.compile(
    r"linux:(?P<boot>[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})"
    r":namespace:(?P<namespace>[0-9]+)"
    r":pid:(?P<pid>[0-9]+):start:(?P<start>[0-9]+):group:(?P<group>[0-9]+)"
    r"\Z"
)


class VerificationError(Exception):
    """A specific independent invariant failed; never an acceptance result."""


def require(condition: bool, message: str) -> None:
    if not condition:
        raise VerificationError(message)


def natural(value: Any, label: str, nullable: bool = False) -> int | None:
    if nullable and value is None:
        return None
    require(type(value) is int and 0 <= value <= 2**63 - 1, f"invalid {label}")
    return value


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def digest(value: Any, label: str) -> str:
    require(isinstance(value, str) and HEX256.fullmatch(value) is not None,
            f"invalid {label} digest")
    return value


def encoded(value: Any, *, sorted_keys: bool = False) -> bytes:
    return json.dumps(value, ensure_ascii=False, sort_keys=sorted_keys,
                      separators=(",", ":"), allow_nan=False).encode("utf-8")


def parsed(value: str | bytes, label: str) -> Any:
    require(isinstance(value, (str, bytes)) and len(value) <= MAX_JSON_BYTES,
            f"invalid or oversized {label} JSON")

    def pairs(items: list[tuple[str, Any]]) -> dict[str, Any]:
        result = {}
        for key, item in items:
            require(key not in result, f"duplicate {label} JSON key")
            result[key] = item
        return result

    def constant(_: str) -> None:
        raise VerificationError(f"non-finite {label} JSON number")

    try:
        return json.loads(value, object_pairs_hook=pairs, parse_constant=constant)
    except (ValueError, UnicodeError, TypeError) as error:
        raise VerificationError(f"malformed {label} JSON") from error


def one(rows: list[dict[str, Any]], label: str) -> dict[str, Any]:
    require(len(rows) == 1, f"expected exactly one {label}; found {len(rows)}")
    return rows[0]


def rows(connection: sqlite3.Connection, sql: str, *arguments: Any) -> list[dict[str, Any]]:
    return [dict(row) for row in connection.execute(sql, arguments)]


def file_sha256(path: Path) -> str:
    result = hashlib.sha256()
    with path.open("rb") as source:
        while block := source.read(1024 * 1024):
            result.update(block)
    return result.hexdigest()


def source_binding(root: Path) -> dict[str, Any]:
    """Independent copy of the documented CI input set, never CI's own result."""
    root = root.resolve()
    directories = ("crates", "apps", "scripts", "migrations", "configs", "workflows",
                   "fixtures", "examples", "references", "planning", ".github", ".cargo")
    names = ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "rustfmt.toml",
             "deny.toml", "THIRD_PARTY_NOTICES.md", "LICENSE", "NOTICE", "AGENTS.md", "CLAUDE.md",
             "docs/ENGINEERING_PRINCIPLES.md", "docs/ADR.md", "docs/ARCHITECTURE.md", "docs/ARCHITECTURE_RUBRIC.md",
             ".gitattributes", "rust-toolchain", "build.rs")
    paths = {root / name for name in names if (root / name).is_file()}
    for directory in directories:
        paths.update(path for path in (root / directory).rglob("*")
                     if path.is_file() and "__pycache__" not in path.parts and path.suffix != ".pyc")
    files = [{"path": path.relative_to(root).as_posix(), "sha256": file_sha256(path)}
             for path in sorted(paths, key=lambda p: p.relative_to(root).as_posix())]
    return {"sha256": sha256(encoded(files, sorted_keys=True)), "files": files}


def process_identity(value: str) -> dict[str, Any]:
    match = IDENTITY.fullmatch(value) if isinstance(value, str) else None
    require(match is not None, "invalid Linux process identity")
    result = {key: int(item) if key != "boot" and item is not None else item
              for key, item in match.groupdict().items()}
    require(result["pid"] > 1 and result["group"] == result["pid"] and result["start"] > 0,
            "invalid Linux process ownership markers")
    require(result["namespace"] > 0, "invalid PID namespace marker")
    return result


def process_artifact(connection: sqlite3.Connection, operation: dict[str, Any], exit_receipt: dict[str, Any]) -> dict[str, Any]:
    """Resolve and independently hash the redacted supervisor receipt preimage."""
    artifact = one(rows(connection, "SELECT * FROM artifacts WHERE artifact_digest=?", exit_receipt["receipt_digest"]),
                   "native process receipt artifact")
    content = bytes(artifact["content"])
    require(0 < len(content) <= 65536 and artifact["byte_count"] == len(content)
            and exit_receipt["receipt_bytes"] == len(content)
            and sha256(content) == exit_receipt["receipt_digest"], "native process receipt artifact hash or length mismatch")
    process = parsed(content, "native process receipt")
    require(isinstance(process, dict) and encoded(process, sorted_keys=True) == content,
            "native process receipt is not a canonical object")
    required = {"schema_version", "operation", "request_digest", "process_identity", "profile", "exit_code", "termination",
                "teardown_scope", "stop_cause", "stdout_sha256", "stdout_bytes", "stdout_truncated", "stderr_sha256",
                "stderr_bytes", "stderr_truncated", "stdin_delivered", "elapsed_ms", "leader_peak_rss_bytes"}
    require(set(process) == required, "native process receipt fields differ from redacted schema")
    require(process["schema_version"] == 1 and process["operation"] == operation["operation_id"]
            and process["request_digest"] == operation["request_digest"]
            and process["process_identity"] == operation["process_identity"]
            and process["exit_code"] == exit_receipt["exit_code"]
            and process["profile"] == "ControlledFixture" and process["teardown_scope"] == "OwnedProcessGroup",
            "native process receipt authority or containment profile mismatch")
    require(process["termination"] in ("Confirmed", "Unknown")
            and (process["termination"] == "Confirmed") == exit_receipt["teardown_confirmed"],
            "native termination receipt and journal disagree")
    require(process["stop_cause"] in ("Exited", "TimedOut", "Cancelled", "OutputLimit", "IoFailure", "ObservationLost"),
            "unknown native process stop cause")
    for field in ("stdout_truncated", "stderr_truncated", "stdin_delivered"):
        require(type(process[field]) is bool, f"invalid process {field}")
    for field in ("stdout_bytes", "stderr_bytes", "elapsed_ms"):
        natural(process[field], "process " + field)
    natural(process["leader_peak_rss_bytes"], "process peak RSS", nullable=True)
    for field in ("stdout_sha256", "stderr_sha256"):
        digest(process[field], "process " + field)
    process_identity(process["process_identity"])
    if operation["state"] == "terminal":
        require(process["termination"] == "Confirmed" and process["stop_cause"] == "Exited"
                and process["stdin_delivered"] is True and process["stdout_truncated"] is False
                and process["stderr_truncated"] is False and process["stderr_bytes"] == 0
                and process["stderr_sha256"] == EMPTY_SHA256,
                "terminal process receipt is truncated, incomplete, or not a clean observed exit")
        if operation["role"] == "builder":
            expected_stdout = b'{"schema_version":1,"completed":true}\n'
            require(process["exit_code"] == 0 and process["stdout_sha256"] == sha256(expected_stdout)
                    and process["stdout_bytes"] == len(expected_stdout), "fixture builder receipt stdout differs from pinned fixture")
    return process


def candidate_manifest(manifest_text: str, manifest_digest: str) -> dict[str, Any]:
    """Validate the frozen manifest without consulting the filesystem."""
    require(sha256(manifest_text.encode()) == digest(manifest_digest, "manifest"),
            "candidate manifest digest differs from stored bytes")
    manifest = parsed(manifest_text, "manifest")
    require(isinstance(manifest, dict) and set(manifest) == {"schema_version", "collector", "base", "files"},
            "unsupported candidate manifest shape")
    require(manifest["schema_version"] == 1 and manifest["collector"] == "git-raw-object-and-native-byte-collector-v1",
            "unsupported candidate collector")
    base = manifest["base"]
    require(isinstance(base, dict) and set(base) == {"commit", "tree"}
            and all(isinstance(value, str) and GIT_OID.fullmatch(value) for value in base.values()),
            "invalid pinned Git base identity")
    files = manifest["files"]
    require(isinstance(files, list) and len(files) <= MAX_FILES, "candidate file limit exceeded")
    expected = []
    for item in files:
        require(isinstance(item, dict) and set(item) == {"path", "sha256", "bytes", "executable"},
                "invalid manifest file shape")
        name = item["path"]
        require(isinstance(name, str) and 0 < len(name.encode()) <= 1024 and "\\" not in name,
                "invalid candidate path")
        path = PurePosixPath(name)
        require(not path.is_absolute() and str(path) == name and all(part not in ("", ".", "..", ".git")
                for part in path.parts) and len(path.parts) <= MAX_DEPTH + 1,
                "candidate path escapes or exceeds depth")
        natural(item["bytes"], "manifest file length")
        require(item["bytes"] <= MAX_FILE_BYTES and type(item["executable"]) is bool,
                "invalid manifest file attributes")
        digest(item["sha256"], "candidate file")
        expected.append({"path": name, "sha256": item["sha256"], "bytes": item["bytes"],
                         "executable": item["executable"]})
    names = [item["path"] for item in expected]
    require(names == sorted(set(names)), "candidate manifest paths are not unique and sorted")
    canonical = {"schema_version": 1, "collector": manifest["collector"],
                 "base": {"commit": base["commit"], "tree": base["tree"]}, "files": expected}
    require(encoded(canonical).decode() == manifest_text, "candidate manifest is not canonical")
    return canonical


def stat_stamp(metadata: os.stat_result) -> tuple[int, ...]:
    # Reading can change atime; it is not part of candidate identity.
    return (metadata.st_dev, metadata.st_ino, metadata.st_mode, metadata.st_nlink,
            metadata.st_size, metadata.st_mtime_ns, metadata.st_ctime_ns)


def scan_candidate(root_fd: int, *, hash_files: bool) -> tuple[list[dict[str, Any]], dict[str, tuple[int, ...]], dict[str, int]]:
    """Bounded descriptor-relative scan; the second scan compares metadata only."""
    found: list[dict[str, Any]] = []
    stamps: dict[str, tuple[int, ...]] = {}
    counters = {"entries": 0, "bytes": 0}
    file_count = 0

    def walk(directory: int, prefix: str, depth: int, initial: os.stat_result) -> None:
        nonlocal file_count
        require(depth <= MAX_DEPTH, "candidate directory depth exceeded")
        stamp = stat_stamp(initial)
        require(stat_stamp(os.fstat(directory)) == stamp, "candidate directory changed while opening")
        stamps[prefix] = stamp
        with os.scandir(directory) as children:
            for child in children:
                counters["entries"] += 1
                require(counters["entries"] <= MAX_ENTRIES, "candidate entry limit exceeded")
                relative = f"{prefix}/{child.name}" if prefix else child.name
                require(child.name != ".git" and len(relative.encode()) <= 1024,
                        "invalid candidate tree entry")
                metadata = child.stat(follow_symlinks=False)
                if stat.S_ISDIR(metadata.st_mode):
                    nested = os.open(child.name, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=directory)
                    try:
                        walk(nested, relative, depth + 1, metadata)
                    finally:
                        os.close(nested)
                    continue
                require(stat.S_ISREG(metadata.st_mode) and metadata.st_nlink == 1,
                        "candidate contains symlink, hardlink, or special file")
                require(metadata.st_size <= MAX_FILE_BYTES, "candidate file byte limit exceeded")
                file_count += 1
                counters["bytes"] += metadata.st_size
                require(counters["bytes"] <= MAX_TREE_BYTES and file_count <= MAX_FILES,
                        "candidate aggregate limits exceeded")
                file_stamp = stat_stamp(metadata)
                stamps[relative] = file_stamp
                if not hash_files:
                    continue
                # A FIFO substituted between stat and open must not block us.
                descriptor = os.open(child.name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory)
                with os.fdopen(descriptor, "rb") as source:
                    before = os.fstat(source.fileno())
                    require(stat.S_ISREG(before.st_mode) and before.st_nlink == 1
                            and stat_stamp(before) == file_stamp, "candidate file changed while opening")
                    content = source.read(MAX_FILE_BYTES + 1)
                    after = os.fstat(source.fileno())
                require(len(content) <= MAX_FILE_BYTES and len(content) == before.st_size
                        and stat_stamp(after) == file_stamp, "candidate file changed while hashing")
                found.append({"path": relative, "sha256": sha256(content), "bytes": len(content),
                              "executable": bool(before.st_mode & 0o111)})
        require(stat_stamp(os.fstat(directory)) == stamp, "candidate directory changed while scanning")

    walk(root_fd, "", 0, os.fstat(root_fd))
    found.sort(key=lambda item: item["path"])
    return found, stamps, counters


def snapshot_bytes(root: Path, manifest_text: str, manifest_digest: str) -> dict[str, Any]:
    """Check frozen bytes and reject observed tree changes, not an atomic FS snapshot."""
    canonical = candidate_manifest(manifest_text, manifest_digest)
    expected = canonical["files"]
    require(all(hasattr(os, flag) for flag in ("O_NOFOLLOW", "O_DIRECTORY", "O_NONBLOCK")),
            "safe no-follow tree reader unavailable on this OS")
    root_fd = os.open(root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        found, stamps, counters = scan_candidate(root_fd, hash_files=True)
        require(found == expected, "actual candidate bytes do not match frozen manifest")
        _, rechecked, _ = scan_candidate(root_fd, hash_files=False)
        require(stamps == rechecked, "candidate tree changed after hashing")
        require(stat_stamp(os.stat(root, follow_symlinks=False)) == stamps[""],
                "candidate root changed while verifying")
    finally:
        os.close(root_fd)
    actual = next((item["sha256"] for item in found if item["path"] == "value.txt"), None)
    effect = next((item for item in found if item["path"] == "effect-count.txt"), None)
    require(effect is not None and effect["sha256"] == sha256(b"1") and effect["bytes"] == 1,
            "controlled fixture effect count is not exactly one")
    return {"manifest_sha256": manifest_digest, "files": len(found), **counters,
            "actual_value_sha256": actual, "oracle_observed": actual == VALUE_SHA256,
            "base": canonical["base"]}


def contract_and_policy(connection: sqlite3.Connection, run: dict[str, Any]) -> dict[str, Any]:
    contract = one(rows(connection, "SELECT * FROM contracts WHERE contract_digest=?", run["contract_digest"]), "contract")
    document = parsed(contract["document_json"], "contract")
    require(sha256(contract["document_json"].encode()) == digest(run["contract_digest"], "contract"),
            "contract hash does not bind stored document")
    expected = {"schema_version": 2, "id": "native-fixture-contract", "version": 1,
                "requirements": [{"criterion_id": "value", "description": "Frozen value.txt must contain exactly 42 followed by newline",
                                  "checker": {"verifier_id": "independent-file-checker", "version": "1", "digest": CHECKER_SHA256},
                                  "expected": {"kind": "boolean", "value": True}, "coverage": ["value.txt"]}]}
    require(document == expected and encoded(expected).decode() == contract["document_json"],
            "contract is not the independently pinned native fixture oracle")
    require(contract["contract_id"] == expected["id"] and contract["version"] == 1, "contract record identity differs")
    requirement = one(rows(connection, "SELECT * FROM requirements WHERE contract_digest=?", run["contract_digest"]), "requirement")
    require(requirement == {"contract_digest": run["contract_digest"], "criterion_id": "value",
                            "checker_id": "independent-file-checker", "checker_version": "1", "checker_digest": CHECKER_SHA256,
                            "expected_json": '{"kind":"boolean","value":true}', "coverage_json": '["value.txt"]'},
            "materialized contract requirement differs from pinned checker and exact coverage")
    policy = one(rows(connection, "SELECT * FROM policies WHERE policy_digest=?", run["policy_digest"]), "policy")
    data = parsed(policy["document_json"], "policy")
    require(sha256(policy["document_json"].encode()) == digest(run["policy_digest"], "policy"), "policy hash mismatch")
    require(data["project_id"] == run["project_id"] == policy["project_id"] and data["revision"] == policy["revision"],
            "policy project or revision mismatch")
    require(data["allowed_engines"] == ["native-fixture"] and data["require_sandbox"] is False,
            "oracle only supports explicitly controlled fixture policy")
    require(data["owner"] == "local-owner" and data["revision"] == 1 and data["schema_version"] == 1
            and data["run_token_limit"] == 1000 and data["attempt_token_limit"] == 500,
            "fixture policy owner or budget recipe differs from independent local controller identity")
    require(data["run_token_limit"] == run["token_limit"], "policy and run token limits differ")
    head = one(rows(connection, "SELECT * FROM project_policy_heads WHERE project_id=?", run["project_id"]), "policy head")
    require(head["policy_digest"] == run["policy_digest"], "run's policy is not current")
    return data


def verify_observation_projection(operation: dict[str, Any], observations: list[dict[str, Any]],
                                  event_states: list[str], claimed: bool) -> None:
    """Reconstruct the fixture journal state, including incomplete histories.

    Receipt authenticity and event/observation pairing are checked by the caller.
    This independent projection must agree at every event, not only at terminal.
    """
    require(len(observations) == len(event_states), "native state event count differs")
    state = "claimed" if claimed else "prepared"
    quarantined = False
    teardown = False
    seen: set[str] = set()
    for observation, recorded_state in zip(observations, event_states):
        kind, payload = observation["kind"], observation["payload"]
        require(state not in ("prepared", "terminal"), "observation outside active native lifecycle")
        if kind == "running":
            require(state == "claimed", "running observation requires fresh claim")
        elif kind == "exited":
            require(state not in ("exited", "effect_confirmed"), "exit observation follows completed exit or effect")
            require(not teardown or payload["teardown_confirmed"], "native teardown proof regressed")
            teardown = payload["teardown_confirmed"]
            quarantined = quarantined or not teardown
        elif kind == "unknown":
            quarantined = True
        elif kind == "reconciled_stopped":
            require(quarantined and bool(operation["process_identity"]),
                    "stopped reconciliation requires quarantined known process")
            teardown = True
            quarantined = False
        elif kind == "effect":
            require(teardown, "effect observation precedes teardown")
        elif kind == "usage":
            require("exited" in seen, "usage observation precedes exit receipt")
        else:
            raise VerificationError("unsupported native observation in projection")
        seen.add(kind)
        # Inventory alone never substitutes for the original exited receipt.
        if quarantined:
            state = "unknown"
        elif teardown and {"exited", "effect", "usage"} <= seen:
            state = "terminal"
        elif "effect" in seen:
            state = "effect_confirmed"
        elif "exited" in seen or "reconciled_stopped" in seen:
            state = "exited"
        else:
            state = "running"
        require(recorded_state == state, "native observation event state differs from reconstructed lifecycle")
    require(operation["state"] == state and operation["quarantined"] == int(quarantined),
            "native state or quarantine projection differs from reconstructed lifecycle")


def validate_native_operations(connection: sqlite3.Connection, run: dict[str, Any], policy: dict[str, Any],
                               attempts: list[dict[str, Any]], verifications: list[dict[str, Any]],
                               events: list[dict[str, Any]]) -> list[dict[str, Any]]:
    operations = rows(connection, "SELECT * FROM native_operations WHERE run_id=? ORDER BY role", run["run_id"])
    require(1 <= len(operations) <= 2, "controlled fixture requires one builder and at most one checker native intent")
    require(len({item["role"] for item in operations}) == len(operations), "duplicate native role")
    attempt = one(attempts, "builder attempt")
    for operation in operations:
        is_builder = operation["role"] == "builder"
        require(operation["role"] in ("builder", "verification"), "invalid native role")
        owner = attempt if is_builder else one(verifications, "verification owner")
        owner_id = owner["attempt_id" if is_builder else "verification_id"]
        require(operation["attempt_id"] == (owner_id if is_builder else None)
                and operation["verification_id"] == (None if is_builder else owner_id), "native owner scope mismatch")
        require(operation["operation_id"] == owner_id + (":native-builder" if is_builder else ":native-checker"),
                "native operation ID is not owner-bound")
        require(operation["principal"] == policy["owner"] and operation["policy_digest"] == run["policy_digest"]
                and operation["fence"] == attempt["fence"] == run["fence"]
                and 0 < operation["revision"] <= run["revision"], "stale native ownership fence, policy, or principal")
        require(operation["profile"] == ("controlled-fixture" if is_builder else "native-checker-controlled")
                and operation["boundary"] == "user_process" and operation["metering"] == ("fixture" if is_builder else "checker"),
                "unexpected native execution or metering profile")
        digest(operation["request_digest"], "native request")
        digest(operation["workspace_digest"], "native workspace")
        binding = parsed(operation["binding_json"], "native binding")
        require(set(binding) == {"engine", "engine_version", "auth_profile", "workspace", "project", "role", "policy", "model"},
                "native binding fields differ")
        expected_binding = {"engine": "native-fixture" if is_builder else "native-checker",
                            "engine_version": "controlled-fixture-v1" if is_builder else "independent-file-checker-v1",
                            "auth_profile": "controlled-fixture" if is_builder else "checker-no-credentials",
                            "project": run["project_id"], "role": "Builder" if is_builder else "Evaluator",
                            "policy": run["policy_digest"], "model": None}
        require(all(binding[key] == value for key, value in expected_binding.items())
                and isinstance(binding["workspace"], str) and Path(binding["workspace"]).is_absolute(),
                "native execution binding differs from independent profile")
        operation["binding"] = binding
        prepared = [event for event in events if event["event_type"] == "native_prepared"
                    and event["payload"].get("operation_id") == operation["operation_id"]]
        prepared = one(prepared, "durable prepared event")
        require(prepared["payload"] == {"operation_id": operation["operation_id"], "role": operation["role"],
                                        "request_digest": operation["request_digest"]}, "prepared event request mismatch")
        claims = rows(connection, "SELECT * FROM dispatch_claims WHERE attempt_id=?", owner_id) if is_builder else rows(
            connection, "SELECT * FROM verification_dispatch_claims WHERE verification_id=?", owner_id)
        claim_events = [event for event in events if event["event_type"] == "native_claimed"
                        and event["payload"].get("operation_id") == operation["operation_id"]]
        claimed = operation["state"] not in ("prepared", "abandoned")
        require(len(claims) == int(claimed) and len(claim_events) == int(claimed), "native one-time claim projection differs")
        if claimed:
            claim = claims[0]
            event = claim_events[0]
            require(event["run_sequence"] > prepared["run_sequence"] and event["payload"] == {
                "operation_id": operation["operation_id"], "revision": operation["revision"], "fence": operation["fence"]},
                "claim is not causally after matching intent")
            if is_builder:
                require(claim == {"attempt_id": owner_id, "engine_id": binding["engine"], "auth_profile": binding["auth_profile"],
                                  "workspace_id": binding["workspace"], "engine_version": binding["engine_version"],
                                  "role": "builder", "policy_digest": run["policy_digest"]}, "builder dispatch identity mismatch")
            else:
                require(claim == {"verification_id": owner_id, "run_revision": operation["revision"], "fence": operation["fence"],
                                  "principal": policy["owner"], "policy_digest": run["policy_digest"]}, "checker dispatch identity mismatch")
        observations = rows(connection, "SELECT * FROM native_observations WHERE operation_id=? ORDER BY sequence", operation["operation_id"])
        require([item["sequence"] for item in observations] == list(range(1, len(observations) + 1)), "native observation sequence gap")
        require(claimed or not observations, "unclaimed native operation has observations")
        matched_events = [event for event in events if event["event_type"] == "native_observed"
                          and event["payload"].get("operation_id") == operation["operation_id"]]
        require(len(matched_events) == len(observations), "native event/observation count mismatch")
        prior_event = claim_events[0]["run_sequence"] if claimed else prepared["run_sequence"]
        seen: dict[str, list[dict[str, Any]]] = {}
        event_states = []
        for observation in observations:
            payload = parsed(observation["payload_json"], "native observation")
            require(isinstance(payload, dict), "native observation must be an object")
            observation["payload"] = payload
            kind = observation["kind"]
            require(kind in ("running", "exited", "effect", "usage", "unknown", "reconciled_stopped"), "unknown native observation kind")
            match = one([event for event in matched_events if event["payload"].get("observation_id") == observation["observation_id"]],
                        "native observation event")
            require(set(match["payload"]) == {"operation_id", "observation_id", "kind", "state"}
                    and match["payload"]["kind"] == kind and match["run_sequence"] > prior_event,
                    "native observation event shape or order differs")
            event_states.append(match["payload"]["state"])
            prior_event = match["run_sequence"]
            if kind in ("running", "exited", "reconciled_stopped"):
                process_identity(payload["process_identity"])
                require(payload["process_identity"] == operation["process_identity"], "native process projection differs from receipt")
            if kind == "exited":
                digest(payload["receipt_digest"], "process receipt")
                require(type(payload["teardown_confirmed"]) is bool, "invalid teardown receipt")
                operation["process_receipt"] = process_artifact(connection, operation, payload)
            if kind == "effect":
                digest(payload["effect_digest"], "native effect")
                require(payload["collector"] == "native-trusted-collector-v1"
                        and payload["effect_digest"] == operation["effect_digest"]
                        and seen.get("exited") and seen["exited"][-1]["teardown_confirmed"] is True,
                        "native effect lacks prior confirmed teardown")
            if kind == "usage":
                digest(payload["receipt_digest"], "usage receipt")
                require(payload["source"] == ("trusted-fixture-v1" if is_builder else "trusted-checker-v1")
                        and payload["session_id"] == operation["operation_id"]
                        and type(payload["input_tokens"]) is int and payload["input_tokens"] == 0
                        and type(payload["output_tokens"]) is int and payload["output_tokens"] == 0
                        and payload["terminal"] is True, "unmetered zero is missing explicit complete trusted provenance")
                require(seen.get("exited") and payload["receipt_digest"] == seen["exited"][-1]["receipt_digest"],
                        "usage receipt is not bound to this exited native process")
            seen.setdefault(kind, []).append(payload)
        for kind in ("running", "exited", "effect", "usage"):
            require(len(seen.get(kind, [])) <= 1, f"duplicate native {kind} observation")
        complete_usage = bool(seen.get("usage"))
        require(operation["usage_complete"] == int(complete_usage)
                and operation["observed_tokens"] == (0 if complete_usage else None), "native unknown usage was converted to zero or lost")
        require((operation["effect_digest"] is not None) == bool(seen.get("effect")), "native effect projection lacks receipt")
        require((operation["process_identity"] is not None) == bool(seen.get("running") or seen.get("exited") or seen.get("reconciled_stopped")),
                "native process identity projection lacks observation")
        confirmed = any(item["teardown_confirmed"] is True for item in seen.get("exited", [])) or bool(seen.get("reconciled_stopped"))
        require(operation["teardown_confirmed"] == int(confirmed), "native teardown projection differs")
        if operation["state"] == "terminal":
            require(confirmed and complete_usage and bool(seen.get("effect")) and operation["quarantined"] == 0,
                    "terminal native operation lacks effect, teardown, usage, or clearance")
            require([item["kind"] for item in observations] == ["running", "exited", "effect", "usage"],
                    "terminal controlled fixture lacks complete independent process lifecycle")
        if operation["state"] == "unknown":
            require(operation["quarantined"] == 1 and bool(seen.get("unknown")), "unknown operation lacks quarantine receipt")
        if operation["state"] in ("prepared", "claimed", "abandoned"):
            require(not observations, "native unobserved state has process receipts")
        verify_observation_projection(operation, observations, event_states, claimed)
        operation["observations"] = observations
        operation["receipts"] = seen
    return operations


def accounting(connection: sqlite3.Connection, run: dict[str, Any], policy: dict[str, Any], attempts: list[dict[str, Any]],
               verifications: list[dict[str, Any]], operations: list[dict[str, Any]], events: list[dict[str, Any]]) -> dict[str, Any]:
    reservations = rows(connection, "SELECT * FROM budget_reservations WHERE run_id=?", run["run_id"])
    require(len(reservations) == len(attempts), "attempt does not have exactly one durable reservation")
    require(not rows(connection, "SELECT * FROM synthetic_usage_settlements WHERE run_id=?", run["run_id"]),
            "synthetic settlement cannot attest native accounting")
    charges = []
    for reservation in [*reservations, *verifications]:
        qa = "verification_id" in reservation
        owner_id = reservation["verification_id" if qa else "attempt_id"]
        matches = [operation for operation in operations if operation["verification_id" if qa else "attempt_id"] == owner_id]
        operation = one(matches, "accounted native owner")
        reserved = natural(reservation["reserved_tokens"], "reserved token count")
        reservation_event = one([event for event in events
                                 if event["event_type"] == ("verification_reserved" if qa else "attempt_reserved")
                                 and event["payload"].get("verification_id" if qa else "attempt_id") == owner_id],
                                "owner reservation event")
        require(reserved == (10 if qa else 100) and reserved == reservation_event["payload"].get("reserved_tokens")
                and reserved <= policy["attempt_token_limit"],
                "native fixture reservation differs from approved recipe, event, or policy limit")
        observed = natural(reservation["observed_tokens"], "observed token count", nullable=True)
        state = reservation["budget_state" if qa else "state"]
        require(state in ("held", "unknown", "settled"), "invalid native budget state")
        if state == "settled":
            require(operation["state"] == "terminal" and operation["usage_complete"] == 1
                    and observed == operation["observed_tokens"], "settled native budget lacks complete terminal receipt")
        elif observed is not None:
            require(operation["usage_complete"] == 1 and observed == operation["observed_tokens"],
                    "unknown usage was recorded as known token count")
        # A running QA row keeps observed_tokens NULL until atomic decision;
        # its native terminal usage receipt may already contain explicit zero.
        charged = observed if state == "settled" else max(reserved, observed or 0)
        charges.append({"owner": owner_id, "role": "verification" if qa else "builder", "state": state,
                        "reserved_tokens": reserved, "observed_tokens": observed, "charged_tokens": charged,
                        "usage_complete": bool(operation["usage_complete"])})
        if not qa:
            ledger = rows(connection, "SELECT * FROM usage_events WHERE attempt_id=?", owner_id)
            sessions = rows(connection, "SELECT * FROM usage_sessions WHERE owner_attempt_id=?", owner_id)
            complete = bool(operation["usage_complete"])
            require(len(ledger) == int(complete) and len(sessions) == int(complete), "native builder ledger does not match terminal receipt")
            require(observed == (operation["observed_tokens"] if complete else None),
                    "builder reservation lost known receipt usage or invented unknown usage")
            if complete:
                event, session = ledger[0], sessions[0]
                binding = operation["binding"]
                for item in (event, session):
                    require(item["engine_id"] == binding["engine"] and item["auth_profile"] == binding["auth_profile"]
                            and item["project_id"] == run["project_id"] and item["session_id"] == operation["operation_id"]
                            and item["epoch"] == 0, "native ledger session scope differs from receipt")
                require(session["mode"] == "delta" and session["input_baseline"] == session["output_baseline"] == 0
                        and event["input_total"] == event["output_total"] == event["input_delta"] == event["output_delta"] == 0,
                        "native unmetered ledger counters differ from explicit receipt")
    independently_charged = sum(item["charged_tokens"] for item in charges)
    require(independently_charged <= 2**63 - 1, "run budget arithmetic overflow")
    projected = one(rows(connection, "SELECT * FROM run_charged_tokens WHERE run_id=?", run["run_id"]), "budget projection")
    require(projected["charged"] == independently_charged, "run budget projection differs from independent arithmetic")
    return {"charged_tokens": independently_charged, "token_limit": run["token_limit"],
            "over_limit": independently_charged > run["token_limit"], "owners": charges,
            "currency_cost": "not_reported; fixture and checker are explicitly unmetered"}


def causal_business_events(connection: sqlite3.Connection, run: dict[str, Any], attempt: dict[str, Any], candidate: dict[str, Any] | None,
                           verifications: list[dict[str, Any]], decisions: list[dict[str, Any]],
                           operations: list[dict[str, Any]], events: list[dict[str, Any]], budget: dict[str, Any]) -> None:
    registered = one([event for event in events if event["event_type"] == "run_registered"], "run registration event")
    require(registered["run_sequence"] == 1 and registered["payload"] == {
        "contract_digest": run["contract_digest"], "policy_digest": run["policy_digest"]}, "run registration contract/policy differs")
    reserved = one([event for event in events if event["event_type"] == "attempt_reserved"], "attempt reservation event")
    require(reserved["payload"] == {"attempt_id": attempt["attempt_id"], "engine": "native-fixture",
                                     "policy_digest": run["policy_digest"], "reserved_tokens": 100}, "builder reservation event scope differs")
    builder = one([item for item in operations if item["role"] == "builder"], "builder intent")
    prepared = one([event for event in events if event["event_type"] == "native_prepared"
                    and event["payload"].get("operation_id") == builder["operation_id"]], "builder intent event")
    require(registered["run_sequence"] < reserved["run_sequence"] < prepared["run_sequence"],
            "builder intent did not follow durable run and reservation")
    frozen = [event for event in events if event["event_type"] == "candidate_frozen"]
    require(len(frozen) == int(candidate is not None), "candidate freeze event projection differs")
    if candidate is not None:
        terminal = one([event for event in events if event["event_type"] == "native_observed"
                        and event["payload"].get("operation_id") == builder["operation_id"]
                        and event["payload"].get("state") == "terminal"], "builder terminal event")
        require(frozen[0]["payload"] == {"candidate_id": candidate["candidate_id"], "manifest_digest": candidate["manifest_digest"]}
                and frozen[0]["run_sequence"] > terminal["run_sequence"], "candidate freeze preceded terminal builder proof")
    qa_reservations = [event for event in events if event["event_type"] == "verification_reserved"]
    require(len(qa_reservations) == len(verifications), "verification reservation event projection differs")
    if verifications:
        verification = verifications[0]
        checker = one([item for item in operations if item["role"] == "verification"], "checker intent")
        qa_prepared = one([event for event in events if event["event_type"] == "native_prepared"
                          and event["payload"].get("operation_id") == checker["operation_id"]], "checker intent event")
        require(candidate is not None and qa_reservations[0]["payload"] == {
            "candidate_id": candidate["candidate_id"], "verification_id": verification["verification_id"],
            "fence": run["fence"], "reserved_tokens": verification["reserved_tokens"]}
            and frozen[0]["run_sequence"] < qa_reservations[0]["run_sequence"] < qa_prepared["run_sequence"],
            "checker intent did not follow current frozen candidate and held verifier reservation")
    decided = [event for event in events if event["event_type"] == "acceptance_decided"]
    require(len(decided) == len(decisions), "decision event projection differs")
    if decisions:
        checker = one([item for item in operations if item["role"] == "verification"], "decided checker")
        terminal = one([event for event in events if event["event_type"] == "native_observed"
                        and event["payload"].get("operation_id") == checker["operation_id"]
                        and event["payload"].get("state") == "terminal"], "checker terminal event")
        require(decided[0]["payload"] == {"candidate_id": candidate["candidate_id"], "state": verifications[0]["state"],
                                          "verification_id": verifications[0]["verification_id"]}
                and decided[0]["run_sequence"] > terminal["run_sequence"], "decision preceded independent terminal checker proof")

    # Reconstruct this fresh fixture's CAS history rather than trusting three
    # mutually matching (but possibly stale) operation/claim/event revisions.
    # Registration starts at (0,1); reserve builder -> (1,2), freeze -> (2,2),
    # reserve QA -> (3,2), decision -> (4,2). Native observations and quarantine
    # preserve the business revision. Retry/abandon/resume are outside this
    # deliberately narrow fixture oracle and must not silently fit its proof.
    revision, fence = 0, 1
    by_operation = {operation["operation_id"]: operation for operation in operations}
    transitions = {"attempt_reserved": (0, 1), "candidate_frozen": (1, 2),
                   "verification_reserved": (2, 2), "acceptance_decided": (3, 2)}
    for event in events:
        kind = event["event_type"]
        if kind == "run_registered":
            require((revision, fence) == (0, 1), "run registration is outside initial ownership phase")
        elif kind in transitions:
            require((revision, fence) == transitions[kind], "business event is outside reconstructed current ownership phase")
            revision += 1
            if kind == "attempt_reserved":
                fence += 1
        elif kind in ("native_prepared", "native_claimed", "native_observed"):
            operation = by_operation.get(event["payload"].get("operation_id"))
            require(operation is not None and (operation["revision"], operation["fence"]) == (revision, fence),
                    "native ownership revision differs from reconstructed current phase")
            if kind == "native_claimed":
                require((event["payload"].get("revision"), event["payload"].get("fence")) == (revision, fence),
                        "native claim is stale for reconstructed current ownership")
        else:
            raise VerificationError("unsupported business event in fresh native fixture ownership proof")
    require((run["revision"], run["fence"]) == (revision, fence) and attempt["fence"] == fence,
            "current run revision or fence differs from reconstructed business history")
    expected_state = ("accepted" if decisions[0]["outcome"] == "accepted" else "needs_repair") if decisions else (
        "awaiting_verification" if candidate is not None else "running")
    require(run["state"] == expected_state, "run state differs from reconstructed native fixture phase")
    builder_budget = one([item for item in budget["owners"] if item["role"] == "builder"], "builder budget phase")
    require(builder_budget["state"] == ("settled" if candidate is not None else "held"),
            "builder budget state differs from frozen candidate phase")
    if verifications:
        qa_budget = one([item for item in budget["owners"] if item["role"] == "verification"], "verification budget phase")
        require(qa_budget["state"] == ("settled" if decisions else "held")
                and qa_budget["observed_tokens"] == (0 if decisions else None),
                "verification budget state differs from atomic decision phase")
    step = one(rows(connection, "SELECT * FROM step_executions WHERE run_id=?", run["run_id"]), "owned implementation step")
    expected_step = "retryable" if decisions and decisions[0]["outcome"] == "rejected" else (
        "succeeded" if candidate is not None else "running")
    require(step["step_id"] == attempt["step_id"] and step["state"] == expected_step,
            "step state differs from atomic freeze or decision phase")


def validate_decision(connection: sqlite3.Connection, run: dict[str, Any], candidate: dict[str, Any],
                      snapshot: dict[str, Any], verifications: list[dict[str, Any]],
                      operations: list[dict[str, Any]], decision: dict[str, Any]) -> dict[str, Any]:
    verification = one(verifications, "current verification")
    builder = one([item for item in operations if item["role"] == "builder"], "builder operation")
    checker = one([item for item in operations if item["role"] == "verification"], "checker operation")
    require(builder["state"] == checker["state"] == "terminal", "decision lacks two independently terminal native operations")
    require(builder["process_identity"] != checker["process_identity"], "builder and checker reuse one process identity")
    require(verification["verifier_execution_id"] not in (candidate["attempt_id"], builder["operation_id"])
            and verification["verification_id"] != candidate["attempt_id"], "builder cannot own its independent verification")
    require(verification["candidate_id"] == decision["candidate_id"] == candidate["candidate_id"] == run["current_candidate_id"]
            and verification["contract_digest"] == decision["contract_digest"] == run["contract_digest"]
            and verification["policy_digest"] == run["policy_digest"]
            and verification["verification_id"] == decision["verification_id"]
            and verification["verifier_profile"] == "native-checker-controlled", "decision is not bound to current candidate, contract, and verifier")
    require(builder["effect_digest"] == checker["workspace_digest"] == candidate["manifest_digest"], "native builder/checker candidate effect differs")
    outcome = "accepted" if snapshot["oracle_observed"] else "rejected"
    require(decision["outcome"] == verification["state"] == outcome, "stored outcome contradicts independent candidate oracle")
    require(run["state"] == ("accepted" if outcome == "accepted" else "needs_repair"), "run state disagrees with independent decision")
    require(decision["decision_id"] == verification["verification_id"] + ":decision", "decision ID is not verification-bound")
    evidence = one(rows(connection, "SELECT * FROM evidence WHERE candidate_id=?", candidate["candidate_id"]), "exact criterion evidence")
    invocation = one(rows(connection, "SELECT * FROM invocations WHERE candidate_id=?", candidate["candidate_id"]), "checker invocation")
    observation = one(rows(connection, "SELECT * FROM verification_observations WHERE verification_id=?", verification["verification_id"]), "checker observation")
    require(invocation["invocation_id"] == verification["verifier_execution_id"] + ":value"
            and evidence["evidence_id"] == verification["verification_id"] + ":value"
            and evidence["invocation_id"] == invocation["invocation_id"] == observation["invocation_id"]
            and observation["evidence_id"] == evidence["evidence_id"], "evidence/invocation provenance differs")
    for item in (evidence, invocation):
        require(item["candidate_id"] == candidate["candidate_id"] and item["contract_digest"] == run["contract_digest"]
                and item["criterion_id"] == "value", "evidence has wrong candidate, contract, or criterion")
    require(invocation["run_id"] == run["run_id"] and invocation["step_id"] == candidate["step_id"]
            and invocation["attempt_id"] == candidate["attempt_id"]
            and invocation["verification_id"] == verification["verification_id"]
            and invocation["checker_id"] == "independent-file-checker" and invocation["checker_version"] == "1"
            and invocation["checker_digest"] == observation["checker_digest"] == CHECKER_SHA256
            and observation["criterion_id"] == "value", "checker execution identity or pinned digest differs")
    observed_json = encoded({"kind": "boolean", "value": snapshot["oracle_observed"]}).decode()
    require(invocation["observed_json"] == observation["observation_json"] == observed_json
            and invocation["coverage_json"] == observation["coverage_json"] == '["value.txt"]',
            "checker observation or exact coverage differs from independent oracle")
    require(evidence["result"] == ("passed" if snapshot["oracle_observed"] else "failed"), "evidence result contradicts bytes")
    require(parsed(decision["evidence_ids_json"], "decision evidence") == [evidence["evidence_id"]], "decision evidence set differs")
    failures = parsed(decision["failures_json"], "decision failures")
    require(isinstance(failures, list) and bool(failures) == (outcome == "rejected"), "decision failure report contradicts result")
    report = parsed(verification["report_json"], "verification report")
    require(report == {"candidate_id": candidate["candidate_id"], "verification_id": verification["verification_id"], "failures": failures},
            "verification report differs from committed decision")
    artifact_hash = digest(evidence["artifact_digest"], "artifact")
    require(invocation["artifact_digest"] == observation["artifact_digest"] == artifact_hash, "artifact provenance differs")
    artifact = one(rows(connection, "SELECT * FROM artifacts WHERE artifact_digest=?", artifact_hash), "checker artifact")
    content = bytes(artifact["content"])
    require(len(content) <= MAX_JSON_BYTES and artifact["byte_count"] == len(content) and sha256(content) == artifact_hash,
            "checker artifact byte count or digest mismatch")
    payload = parsed(content, "checker artifact")
    require(encoded(payload, sorted_keys=True) == content, "checker artifact is not canonical")
    expected_artifact = {"schema_version": 1, "collector": "independent-file-checker-v1", "verification": verification["verification_id"],
                         "candidate": candidate["candidate_id"], "candidate_digest": candidate["manifest_digest"],
                         "contract_digest": run["contract_digest"], "criterion_id": "value", "observed": snapshot["oracle_observed"],
                         "actual_sha256": snapshot["actual_value_sha256"], "oracle_sha256": CHECKER_SHA256}
    require(set(payload) == set(expected_artifact) | {"process"}
            and all(payload[key] == value for key, value in expected_artifact.items()), "artifact does not bind independent observation")
    process = payload["process"]
    require(process == checker["process_receipt"], "checker artifact embeds a different supervisor receipt")
    expected_process = {"schema_version": 1, "operation": checker["operation_id"], "request_digest": checker["request_digest"],
                        "process_identity": checker["process_identity"], "profile": "ControlledFixture", "termination": "Confirmed",
                        "teardown_scope": "OwnedProcessGroup", "stop_cause": "Exited", "stdin_delivered": True,
                        "exit_code": 0 if snapshot["oracle_observed"] else 1, "stdout_truncated": False,
                        "stderr_truncated": False, "stderr_bytes": 0, "stderr_sha256": EMPTY_SHA256}
    require(isinstance(process, dict) and set(process) == set(expected_process) | {"stdout_bytes", "stdout_sha256", "elapsed_ms", "leader_peak_rss_bytes"}
            and all(process[key] == value and type(process[key]) is type(value) for key, value in expected_process.items()),
            "checker process receipt is incomplete or scope-bound incorrectly")
    natural(process["elapsed_ms"], "process elapsed milliseconds")
    natural(process["leader_peak_rss_bytes"], "process peak RSS", nullable=True)
    process_hash = sha256(encoded(process, sorted_keys=True))
    require(process_hash == checker["receipts"]["exited"][0]["receipt_digest"]
            == checker["receipts"]["usage"][0]["receipt_digest"], "checker receipt digest does not bind native process and usage")
    stdout = encoded({"schema_version": 1, "candidate_digest": candidate["manifest_digest"], "contract_digest": run["contract_digest"],
                      "criterion_id": "value", "coverage": ["value.txt"], "observed": snapshot["oracle_observed"],
                      "actual_sha256": snapshot["actual_value_sha256"]}) + b"\n"
    require(process["stdout_bytes"] == len(stdout) and process["stdout_sha256"] == sha256(stdout), "checker stdout hash or length differs from exact oracle output")
    effect = {"schema_version": 1, "verification": verification["verification_id"], "verifier_execution": verification["verifier_execution_id"],
              "candidate": candidate["candidate_id"], "candidate_digest": candidate["manifest_digest"], "contract": run["contract_digest"],
              "accepted": snapshot["oracle_observed"], "observations": [{"evidence": evidence["evidence_id"],
                "invocation": invocation["invocation_id"], "criterion": "value", "artifact": artifact_hash,
                "checker": CHECKER_SHA256, "observed": observed_json, "coverage": '["value.txt"]'}]}
    effect_hash = sha256(encoded(effect, sorted_keys=True))
    require(effect_hash == checker["effect_digest"], "native verification effect digest differs from exact decision provenance")
    require(builder["receipts"]["exited"][0]["exit_code"] == 0
            and checker["receipts"]["exited"][0]["exit_code"] == process["exit_code"], "native exit receipt disagrees with collected result")
    return {"outcome": outcome, "verification_id": verification["verification_id"], "decision_id": decision["decision_id"],
            "artifact_sha256": artifact_hash, "checker_receipt_sha256": process_hash, "native_verification_effect_sha256": effect_hash,
            "exact_coverage": ["value.txt"], "checker_sha256": CHECKER_SHA256}


def verify(database: Path, run_id: str, expected: str, candidate_root: Path | None = None,
           source_root: Path | None = None, *, historical_v8: bool = False) -> dict[str, Any]:
    """Verify current V9; historical replay must explicitly opt in to V8."""
    require(expected in ("accepted", "rejected", "incomplete"), "invalid expected outcome")
    source_root = Path(__file__).resolve().parents[1] if source_root is None else source_root.resolve(strict=True)
    database = database.resolve(strict=True)
    require(database.is_file(), "database is not a file")
    connection = sqlite3.connect(database.as_uri() + "?mode=ro", uri=True, timeout=5)
    connection.row_factory = sqlite3.Row
    try:
        connection.execute("PRAGMA query_only=ON")
        connection.execute("BEGIN")
        require([row[0] for row in connection.execute("PRAGMA quick_check")] == ["ok"], "SQLite consistency check failed")
        require(not list(connection.execute("PRAGMA foreign_key_check")), "SQLite foreign key check failed")
        migrations = rows(connection, "SELECT * FROM schema_migrations ORDER BY version")
        expected_version = 8 if historical_v8 else 9
        require([item["version"] for item in migrations] == list(range(1, expected_version + 1)),
                "unsupported native schema migration chain")
        user_version = connection.execute("PRAGMA user_version").fetchone()[0]
        require(user_version == migrations[-1]["version"],
                "SQLite user_version differs from supported migration history")
        for migration in migrations:
            digest(migration["digest"], "migration")
            migration_path = one([{"path": path} for path in (source_root / "migrations").glob(f'{migration["version"]:04d}_*.sql')], "migration source")["path"]
            require(file_sha256(migration_path) == migration["digest"], "database migration digest differs from supplied source")
        run = one(rows(connection, "SELECT * FROM runs WHERE run_id=?", run_id), "selected run")
        require(run["project_id"] == "native-fixture-project" and run["task_id"] == "native-fixture-task" and run["task_version"] == 1,
                "unsupported fixture task scope")
        if user_version == 9:
            require(not rows(connection, "SELECT 1 FROM approved_plans WHERE project_id=? AND task_id=? AND task_version=?",
                             run["project_id"], run["task_id"], run["task_version"]),
                    "plan-aware execution has no independent acceptance contract yet")
        policy = contract_and_policy(connection, run)
        attempts = rows(connection, "SELECT * FROM attempts WHERE run_id=?", run_id)
        attempt = one(attempts, "builder attempt")
        require(attempt["engine_id"] == "native-fixture" and attempt["attempt_id"] == run_id + ":attempt-1"
                and attempt["step_id"] == run_id + ":implementation", "unexpected native attempt scope")
        authorization = one(rows(connection, "SELECT * FROM attempt_authorizations WHERE attempt_id=?", attempt["attempt_id"]), "attempt authorization")
        require(authorization["principal"] == policy["owner"] and authorization["policy_digest"] == run["policy_digest"]
                and authorization["boundary"] == "user_process", "attempt authorization scope differs")
        events = rows(connection, "SELECT * FROM events WHERE run_id=? ORDER BY run_sequence", run_id)
        require([item["run_sequence"] for item in events] == list(range(1, len(events) + 1)), "durable run event sequence gap")
        for event in events:
            event["payload"] = parsed(event["payload_json"], "event")
            require(isinstance(event["payload"], dict), "durable event payload must be an object")
        verifications = rows(connection, "SELECT * FROM verification_runs WHERE run_id=?", run_id)
        require(len(verifications) <= 1, "unexpected additional native verification")
        operations = validate_native_operations(connection, run, policy, attempts, verifications, events)
        budget = accounting(connection, run, policy, attempts, verifications, operations, events)
        candidates = rows(connection, "SELECT * FROM candidates WHERE run_id=?", run_id)
        require(len(candidates) <= 1, "unexpected additional candidate")
        candidate = candidates[0] if candidates else None
        snapshot = None
        if candidate is not None:
            require(candidate["candidate_id"] == run["current_candidate_id"] == attempt["attempt_id"] + ":native-candidate"
                    and candidate["attempt_id"] == attempt["attempt_id"] and candidate["step_id"] == attempt["step_id"]
                    and candidate["contract_digest"] == run["contract_digest"], "frozen candidate identity differs from current owned run")
            builder = one([item for item in operations if item["role"] == "builder"], "frozen candidate builder")
            require(builder["state"] == "terminal" and builder["effect_digest"] == candidate["manifest_digest"]
                    and attempt["state"] == "succeeded" and attempt["effect_certainty"] == "confirmed",
                    "frozen candidate lacks completed native builder")
            root = candidate_root if candidate_root is not None else database.parent / "execution" / "candidate"
            snapshot = snapshot_bytes(root, candidate["manifest_json"], candidate["manifest_digest"])
        else:
            require(run["current_candidate_id"] is None, "run points to nonexistent candidate")
        decisions = rows(connection, "SELECT * FROM acceptance_decisions WHERE run_id=?", run_id)
        require(len(decisions) <= 1, "unexpected additional native decision")
        causal_business_events(connection, run, attempt, candidate, verifications, decisions, operations, events, budget)
        decision_evidence = None
        if decisions:
            require(candidate is not None and snapshot is not None, "decision has no actual frozen candidate")
            decision_evidence = validate_decision(connection, run, candidate, snapshot, verifications, operations, decisions[0])
            actual = decision_evidence["outcome"]
        else:
            require(run["state"] != "accepted" and all(item["state"] not in ("accepted", "rejected") for item in verifications),
                    "accepted projection has no independently verifiable decision")
            require(not rows(connection, "SELECT * FROM invocations WHERE run_id=?", run_id)
                    and not rows(connection, "SELECT e.* FROM evidence e JOIN candidates c ON c.candidate_id=e.candidate_id WHERE c.run_id=?", run_id),
                    "uncommitted native decision left invocation/evidence projections")
            actual = "incomplete"
        require(actual == expected, f"expected {expected}, independently observed {actual}")
        return {"schema_version": 1, "verified": True, "expected": expected, "actual": actual,
                "run_id": run_id, "run_state": run["state"], "database": str(database),
                "schema_versions": [item["version"] for item in migrations], "schema_user_version": user_version,
                "migration_source_verified": True,
                "contract_sha256": run["contract_digest"], "policy_sha256": run["policy_digest"],
                "snapshot": snapshot, "decision": decision_evidence, "accounting": budget,
                "operations": [{key: item[key] for key in ("operation_id", "role", "state", "process_identity", "request_digest",
                                   "effect_digest", "usage_complete", "observed_tokens", "teardown_confirmed", "quarantined")}
                               for item in operations],
                "counts": {"attempts": len(attempts), "verifications": len(verifications), "native_operations": len(operations),
                           "decisions": len(decisions), "events": len(events)},
                "scope": "independent read-only oracle for controlled Linux native file fixture",
                "limitations": ["No live provider, authenticated network transport, sandbox containment, remote CI, or three-OS claim.",
                                "Process receipt preimages are checked; executable/argv/request preimages are not retained and only request digest bindings are checked.",
                                "Hashes bind the supplied records and bytes; they do not authenticate against an administrator replacing all inputs.",
                                "Filesystem metadata is rechecked after hashing; verification still requires a frozen candidate, not a concurrently mutable or adversarial filesystem.",
                                "Incomplete means no valid terminal acceptance; it does not prove an unrecorded process is absent."],
                "recorded_at": datetime.datetime.now(datetime.timezone.utc).isoformat()}
    finally:
        connection.close()


def result_or_error(database: Path, run_id: str, expected: str, candidate_root: Path | None = None,
                    source_root: Path | None = None) -> dict[str, Any]:
    try:
        return verify(database, run_id, expected, candidate_root, source_root)
    except (VerificationError, sqlite3.Error, OSError, KeyError, TypeError, ValueError) as error:
        return {"schema_version": 1, "verified": False, "run_id": run_id, "expected": expected,
                "error": str(error), "error_type": type(error).__name__,
                "scope": "independent read-only oracle for controlled Linux native file fixture"}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--database", type=Path, required=True)
    parser.add_argument("--run", required=True)
    parser.add_argument("--expect", choices=("accepted", "rejected", "incomplete"), required=True)
    parser.add_argument("--candidate-root", type=Path)
    parser.add_argument("--source-root", type=Path, help="Verify migration digests against this repository (default: oracle repository root)")
    parser.add_argument("--output", type=Path, help="New receipt file outside the candidate; never overwrite")
    arguments = parser.parse_args()
    if arguments.output:
        # Explicit receipt output is separate from read-only verification. Check
        # early, then use exclusive creation to close the overwrite race.
        if arguments.output.exists() or arguments.output.is_symlink():
            parser.error("output receipt must be a new file")
        database = arguments.database.resolve()
        candidate = (arguments.candidate_root or database.parent / "execution" / "candidate").resolve()
        output_path = arguments.output.resolve()
        protected = {database, *(database.with_name(database.name + suffix) for suffix in ("-wal", "-shm", "-journal"))}
        if output_path in protected or output_path.is_relative_to(candidate):
            parser.error("output receipt must not overlap database or frozen candidate")
    result = result_or_error(arguments.database, arguments.run, arguments.expect,
                             arguments.candidate_root, arguments.source_root)
    output = json.dumps(result, ensure_ascii=False, indent=2) + "\n"
    if arguments.output:
        try:
            with arguments.output.open("x", encoding="utf-8") as receipt:
                receipt.write(output)
        except OSError as error:
            print(f"cannot write new oracle receipt: {error}", file=sys.stderr)
            return 1
    print(output, end="")
    return 0 if result["verified"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
