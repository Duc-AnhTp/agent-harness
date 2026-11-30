"""Inventory exact Cargo.lock packages; not a replacement for license text review.

Uses Cargo's resolved graph including target-specific packages. Runtime dependency
code is not vendored in this source archive. Binary releases must bundle applicable
license and notice texts, especially bundled SQLite, according to release policy.
"""
from pathlib import Path
import argparse
import json
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]

def generate():
    data = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--all-features"],
        cwd=ROOT, text=True
    ))
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text())
    checksums = {(p["name"], p["version"]): p.get("checksum") for p in lock["package"]}
    rows = []
    for package in sorted(data["packages"], key=lambda p: (p["name"], p["version"])):
        if package["id"] in data["workspace_members"]:
            continue
        if not package.get("license"):
            raise SystemExit(f"Missing declared license: {package['name']}")
        rows.append((package["name"], package["version"], package["license"],
                     package.get("repository") or package.get("homepage") or "", checksums[(package["name"], package["version"])] or "non-registry"))
    lines = ["# Third-party dependency inventory", "", 
             "Generated from Cargo.lock and cargo metadata. Declared SPDX expressions are inventory, not a legal audit.", "",
             "The S1.1 archive contains project source and fixtures; dependency sources/binaries are downloaded by Cargo, not bundled here.",
             "Before distributing a compiled binary, collect and review the actual license/NOTICE texts of the linked dependencies, including the SQLite C code bundled by libsqlite3-sys. A passing cargo-deny license check does not generate those texts.", "",
             "| Package | Version | Declared license | Upstream | Registry SHA-256 |", "|---|---|---|---|---|"]
    for name, version, license_id, url, checksum in rows:
        lines.append(f"| {name} | {version} | {license_id} | {url} | {checksum} |")
    return "\n".join(lines) + "\n"

if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    path = ROOT / "THIRD_PARTY_NOTICES.md"
    text = generate()
    if args.check:
        if not path.exists() or path.read_text() != text:
            raise SystemExit("THIRD_PARTY_NOTICES.md is stale; regenerate it")
        print("PASS: dependency inventory matches the locked Cargo graph")
    else:
        path.write_text(text)
        print(f"Wrote {path.name}")
