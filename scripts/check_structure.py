"""Check every declared Cargo dependency edge and the shipped artifact links.

This is a manifest guard, not a Rust semantic analyzer or vulnerability audit.
Cargo build/tests still validate code and the resolved external dependency graph.
"""
from pathlib import Path
import argparse
import fnmatch
import json
import re
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
# Editions before 2024 still accept the underscore aliases. Inspect both so
# changing spelling cannot hide a build/dev dependency from this guard.
DEPENDENCY_KINDS = ('dependencies', 'dev-dependencies', 'build-dependencies', 'dev_dependencies', 'build_dependencies')
ALLOWED_INTERNAL = {
    'harness-domain': set(),
    'harness-application': {'harness-domain'},
    'harness-adapters': {'harness-domain', 'harness-application'},
    'harness-protocol': set(),
    'harness-cli': {'harness-domain', 'harness-application', 'harness-adapters', 'harness-protocol'},
}
ALLOWED_EXTERNAL = {
    'harness-domain': set(),
    'harness-application': set(),
    'harness-protocol': {'serde', 'serde_json', 'schemars'},
}


class ArchitectureError(ValueError):
    pass


def read_manifest(path):
    try:
        return tomllib.loads(path.read_text(encoding='utf-8'))
    except (OSError, tomllib.TOMLDecodeError) as error:
        raise ArchitectureError(f'{path}: {error}') from error


def workspace_members(root, document):
    workspace = document.get('workspace', {})
    patterns = workspace.get('members', [])
    excludes = workspace.get('exclude', [])
    found = set()
    if 'package' in document:
        found.add(root)
    for pattern in patterns:
        if Path(pattern).is_absolute() or '..' in Path(pattern).parts:
            raise ArchitectureError(f'workspace member escapes project: {pattern}')
        paths = sorted(root.glob(pattern))
        if not paths:
            raise ArchitectureError(f'workspace member pattern matches nothing: {pattern}')
        for path in paths:
            relative = path.relative_to(root).as_posix()
            if any(fnmatch.fnmatchcase(relative, excluded) for excluded in excludes):
                continue
            resolved = path.resolve()
            if not resolved.is_relative_to(root):
                raise ArchitectureError(f'workspace member resolves outside project: {path}')
            if not (resolved / 'Cargo.toml').is_file():
                raise ArchitectureError(f'member has no manifest: {path}')
            found.add(resolved)
    if not found:
        raise ArchitectureError('workspace has no members')
    return sorted(found)


def dependency_tables(document):
    for kind in DEPENDENCY_KINDS:
        yield kind, document.get(kind, {})
    for target, target_document in document.get('target', {}).items():
        if not isinstance(target_document, dict):
            raise ArchitectureError(f'invalid target table: {target}')
        for kind in DEPENDENCY_KINDS:
            yield f'target.{target}.{kind}', target_document.get(kind, {})


def dependency_identity(alias, value, member, root, inherited, manifest_by_path):
    if isinstance(value, str):
        settings, base = {'version': value}, member
    elif isinstance(value, dict):
        settings, base = dict(value), member
    else:
        raise ArchitectureError(f'invalid dependency declaration: {alias}')
    if settings.get('workspace') is True:
        forbidden = set(settings) - {'workspace', 'features', 'optional', 'default-features', 'default_features', 'public'}
        if forbidden:
            raise ArchitectureError(f'workspace dependency {alias} overrides source/package: {sorted(forbidden)}')
        if alias not in inherited:
            raise ArchitectureError(f'workspace dependency is not defined: {alias}')
        value = inherited[alias]
        settings = {'version': value} if isinstance(value, str) else dict(value)
        if settings.get('workspace'):
            raise ArchitectureError(f'recursive workspace inheritance: {alias}')
        base = root
    package = settings.get('package', alias)
    if not isinstance(package, str) or not package:
        raise ArchitectureError(f'invalid package name for alias {alias}')
    path = settings.get('path')
    resolved = None
    if path is not None:
        resolved = (base / path).resolve()
        if resolved not in manifest_by_path:
            raise ArchitectureError(f'unregistered path dependency {alias}: {resolved}')
        actual = manifest_by_path[resolved]['package']['name']
        if package != actual:
            raise ArchitectureError(f'alias {alias} declares {package}, path contains {actual}')
        package = actual
    return package, resolved


def check_dependencies(root):
    root = Path(root).resolve()
    workspace = read_manifest(root / 'Cargo.toml')
    inherited = workspace.get('workspace', {}).get('dependencies', {})
    manifest_by_path = {path: read_manifest(path / 'Cargo.toml') for path in workspace_members(root, workspace)}
    members = {}
    for path, document in manifest_by_path.items():
        name = document.get('package', {}).get('name')
        if not isinstance(name, str) or name not in ALLOWED_INTERNAL:
            raise ArchitectureError(f'{path}: unregistered architectural member {name!r}')
        if name in members:
            raise ArchitectureError(f'duplicate workspace package name: {name}')
        members[name] = path
    graph = {name: set() for name in members}
    for name, member in members.items():
        document = manifest_by_path[member]
        if name in {'harness-domain', 'harness-application'}:
            build = document['package'].get('build')
            if build not in (None, False) or (build is None and (member / 'build.rs').exists()):
                raise ArchitectureError(f'{name}: build scripts are forbidden in core crates')
        for scope, dependencies in dependency_tables(document):
            if not isinstance(dependencies, dict):
                raise ArchitectureError(f'{name} {scope}: dependency table must be a table')
            for alias, value in dependencies.items():
                package, path = dependency_identity(alias, value, member, root, inherited, manifest_by_path)
                if package in members:
                    if path != members[package]:
                        raise ArchitectureError(f'{name} {scope}: internal {package} must resolve to its workspace path')
                    if package not in ALLOWED_INTERNAL[name]:
                        raise ArchitectureError(f'dependency direction violated: {name} -> {package} ({scope}, alias={alias})')
                    graph[name].add(package)
                elif name in ALLOWED_EXTERNAL and package not in ALLOWED_EXTERNAL[name]:
                    raise ArchitectureError(f'external dependency forbidden: {name} -> {package} ({scope}, alias={alias})')
    active, visited = set(), set()

    def visit(name):
        if name in active:
            raise ArchitectureError(f'cycle in workspace graph at {name}')
        if name in visited:
            return
        active.add(name)
        for dependency in graph[name]:
            visit(dependency)
        active.remove(name)
        visited.add(name)

    for name in graph:
        visit(name)
    return graph


def check_artifacts(root):
    root = Path(root).resolve()
    for path in [*root.glob('*.toml'), *root.glob('configs/*.toml'), *root.glob('workflows/*.toml')]:
        read_manifest(path)
    document = json.loads((root / 'examples/contract.json').read_text(encoding='utf-8'))
    if document.get('schema_version') not in {1, 2} or not document.get('requirements'):
        raise ArchitectureError('example contract must declare a supported schema and requirements')
    for path in [*root.glob('*.md'), *root.glob('docs/*.md')]:
        for target in re.findall(r'\]\(([^)]+)\)', path.read_text(encoding='utf-8')):
            if '://' in target or target.startswith('#'):
                continue
            target = target.split('#', 1)[0]
            if not (path.parent / target).exists():
                raise ArchitectureError(f'broken local link in {path.name}: {target}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=ROOT)
    args = parser.parse_args()
    try:
        graph = check_dependencies(args.root)
        check_artifacts(args.root)
    except (ArchitectureError, OSError, ValueError) as error:
        print(f'FAIL: {error}', file=sys.stderr)
        return 1
    print(f'PASS: {len(graph)}-crate manifest boundaries (normal/dev/build/target/alias/workspace), TOML, contract example, documentation links')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
