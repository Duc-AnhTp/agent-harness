"""Regression cases for version drift that the original static gate missed."""
from pathlib import Path
import tempfile
import unittest

from check_release_version import ReleaseVersionError, check_versions
from check_structure import ArchitectureError


class ReleaseVersionTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        self.write('Cargo.toml', '''[workspace]
members=["crates/*"]
[workspace.package]
version="0.2.1"
[workspace.dependencies]
harness-domain={path="crates/domain",version="=0.2.1"}
''')
        self.write('crates/domain/Cargo.toml', '[package]\nname="harness-domain"\nversion.workspace=true\n')
        self.write('crates/application/Cargo.toml', '[package]\nname="harness-application"\nversion.workspace=true\n')
        self.write('Cargo.lock', '''version=4
[[package]]
name="harness-domain"
version="0.2.1"
[[package]]
name="harness-application"
version="0.2.1"
''')
        for name in ('README.md', 'IMPLEMENTATION_STATUS.md'):
            self.write(name, '<!-- workspace-version: 0.2.1 -->\n')

    def write(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding='utf-8')

    def append_dependency(self, text):
        with (self.root / 'crates/application/Cargo.toml').open('a', encoding='utf-8') as stream:
            stream.write(text)

    def test_workspace_inheritance_is_valid(self):
        self.append_dependency('[dependencies]\nharness-domain.workspace=true\n')
        self.assertEqual(check_versions(self.root), '0.2.1')

    def test_actual_maintenance_candidate_stale_direct_pin_is_rejected(self):
        self.append_dependency('[dependencies]\nharness-domain={path="../domain",version="=0.2.0"}\n')
        with self.assertRaisesRegex(ReleaseVersionError, 'exact pin =0.2.1'):
            check_versions(self.root)

    def test_target_dev_build_aliases_cannot_hide_stale_pins(self):
        for scope in ('dev-dependencies', 'build-dependencies', 'dev_dependencies',
                      "target.'cfg(windows)'.dependencies", "target.'cfg(unix)'.build_dependencies"):
            with self.subTest(scope=scope):
                self.write('crates/application/Cargo.toml', '[package]\nname="harness-application"\nversion.workspace=true\n')
                self.append_dependency(f'[{scope}]\nrenamed={{package="harness-domain",path="../domain",version="=0.2.0"}}\n')
                with self.assertRaises(ReleaseVersionError):
                    check_versions(self.root)

    def test_unpinned_path_dependency_is_rejected(self):
        self.append_dependency('[dependencies]\nharness-domain={path="../domain"}\n')
        with self.assertRaises(ReleaseVersionError):
            check_versions(self.root)

    def test_internal_registry_dependency_is_rejected(self):
        self.append_dependency('[dependencies]\nharness-domain="=0.2.1"\n')
        with self.assertRaises(ReleaseVersionError):
            check_versions(self.root)

    def test_unused_workspace_alias_still_requires_current_pin(self):
        with (self.root / 'Cargo.toml').open('a', encoding='utf-8') as stream:
            stream.write('old={package="harness-domain",path="crates/domain",version="=0.2.0"}\n')
        with self.assertRaises(ReleaseVersionError):
            check_versions(self.root)

    def test_inherited_alias_resolves_from_workspace_root(self):
        with (self.root / 'Cargo.toml').open('a', encoding='utf-8') as stream:
            stream.write('alias={package="harness-domain",path="crates/domain",version="=0.2.1"}\n')
        self.append_dependency('[dependencies]\nalias.workspace=true\n')
        self.assertEqual(check_versions(self.root), '0.2.1')

    def test_path_alias_requires_explicit_package_identity(self):
        self.append_dependency('[dependencies]\nalias={path="../domain",version="=0.2.1"}\n')
        with self.assertRaisesRegex(ArchitectureError, 'path contains harness-domain'):
            check_versions(self.root)

    def test_missing_workspace_alias_fails_closed(self):
        self.append_dependency('[dependencies]\nmissing.workspace=true\n')
        with self.assertRaises(ArchitectureError):
            check_versions(self.root)

    def test_registry_lockfile_cannot_impersonate_workspace_package(self):
        path = self.root / 'Cargo.lock'
        text = path.read_text(encoding='utf-8')
        path.write_text(text.replace('name="harness-domain"', 'source="registry+https://example.invalid/index"\nname="harness-domain"'), encoding='utf-8')
        with self.assertRaises(ReleaseVersionError):
            check_versions(self.root)

    def test_stale_or_duplicate_release_markers_are_rejected(self):
        for text in ('<!-- workspace-version: 0.2.0 -->', '<!-- workspace-version: 0.2.1 -->\n<!-- workspace-version: 0.2.1 -->'):
            with self.subTest(text=text):
                self.write('README.md', text)
                with self.assertRaises(ReleaseVersionError):
                    check_versions(self.root)


if __name__ == '__main__':
    unittest.main(verbosity=2)
