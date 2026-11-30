"""Check release identity and every effective internal Cargo version pin.

Cargo still resolves the dependency graph. This early guard additionally checks
unused workspace declarations and target/dev/build edges on the current host.
"""
from pathlib import Path
import argparse
import re
import sys

from check_structure import (
    ArchitectureError, dependency_identity, dependency_tables, read_manifest,
    workspace_members,
)

ROOT = Path(__file__).resolve().parents[1]


class ReleaseVersionError(ValueError):
    pass


def check_versions(root):
    root = Path(root).resolve()
    document = read_manifest(root / 'Cargo.toml')
    workspace = document['workspace']
    version = workspace['package']['version']
    inherited = workspace.get('dependencies', {})
    manifests = {
        member: read_manifest(member / 'Cargo.toml')
        for member in workspace_members(root, document)
    }
    internal = {manifest['package']['name']: member for member, manifest in manifests.items()}
    lock = read_manifest(root / 'Cargo.lock')

    def check_pin(alias, value, member, scope):
        package, path = dependency_identity(alias, value, member, root, inherited, manifests)
        if package not in internal:
            return
        settings = {'version': value} if isinstance(value, str) else value
        if settings.get('workspace') is True:
            settings = inherited[alias]
            if isinstance(settings, str):
                settings = {'version': settings}
        if path != internal[package] or settings.get('version') != '=' + version:
            raise ReleaseVersionError(
                f'{member.relative_to(root)} {scope} {alias}: internal {package} '
                f'must use its workspace path and exact pin ={version}'
            )

    # Check declarations even when no member happens to inherit them today.
    for alias, value in inherited.items():
        check_pin(alias, value, root, 'workspace.dependencies')

    for member, manifest in manifests.items():
        package = manifest['package']
        if package.get('version') not in ({'workspace': True}, version):
            raise ReleaseVersionError(f'wrong member version: {member.relative_to(root)}')
        entries = [row for row in lock.get('package', []) if row['name'] == package['name']]
        if len(entries) != 1 or entries[0]['version'] != version or 'source' in entries[0]:
            raise ReleaseVersionError(f'wrong lockfile identity: {package["name"]}')
        for scope, dependencies in dependency_tables(manifest):
            for alias, value in dependencies.items():
                check_pin(alias, value, member, scope)
    for filename in ('README.md', 'IMPLEMENTATION_STATUS.md'):
        text = (root / filename).read_text(encoding='utf-8')
        if re.findall(r'<!-- workspace-version: ([^ ]+) -->', text) != [version]:
            raise ReleaseVersionError(f'stale release marker: {filename}')
    return version


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=ROOT)
    args = parser.parse_args()
    try:
        version = check_versions(args.root)
    except (ArchitectureError, ReleaseVersionError, OSError, KeyError, TypeError) as error:
        print(f'FAIL: {error}', file=sys.stderr)
        return 1
    print(f'PASS: workspace, lockfile, all effective internal pins and release markers match {version}')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
