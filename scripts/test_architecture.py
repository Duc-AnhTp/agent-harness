"""Negative fixtures exercise dependency-boundary bypasses independently of code."""
from pathlib import Path
import tempfile
import unittest

from check_structure import ArchitectureError, check_dependencies


NAMES = ['domain', 'application', 'adapters', 'protocol', 'cli']


class ArchitectureGuardTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.root = Path(self.directory.name)
        self.workspace = '[workspace]\nmembers=["crates/*"]\n'
        (self.root / 'Cargo.toml').write_text(self.workspace)
        for name in NAMES:
            path = self.root / 'crates' / name
            path.mkdir(parents=True)
            (path / 'Cargo.toml').write_text(f'[package]\nname="harness-{name}"\nversion="0.1.0"\n')

    def tearDown(self):
        self.directory.cleanup()

    def append(self, name, text):
        path = self.root / 'crates' / name / 'Cargo.toml'
        path.write_text(path.read_text() + text)

    def assert_forbidden(self, name, scope, dependency):
        self.append(name, f'\n[{scope}]\n{dependency}\n')
        with self.assertRaises(ArchitectureError):
            check_dependencies(self.root)

    def test_normal_allowed_dependency_and_workspace_globs(self):
        self.append('application', '\n[dependencies]\nharness-domain={path="../domain"}\n')
        graph = check_dependencies(self.root)
        self.assertEqual(graph['harness-application'], {'harness-domain'})
        self.assertEqual(len(graph), 5)

    def test_reverse_direct_dependency_is_rejected(self):
        self.assert_forbidden('domain', 'dependencies', 'harness-application={path="../application"}')

    def test_renamed_internal_dependency_is_rejected(self):
        self.assert_forbidden('domain', 'dependencies', 'hidden={package="harness-adapters",path="../adapters"}')

    def test_path_target_identifies_actual_package_even_without_package_key(self):
        self.assert_forbidden('domain', 'dependencies', 'serde={path="../adapters"}')

    def test_dev_dependency_cannot_bypass_boundary(self):
        self.assert_forbidden('application', 'dev-dependencies', 'sqlx="1"')

    def test_build_dependency_cannot_bypass_boundary(self):
        self.assert_forbidden('domain', 'build-dependencies', 'tokio="1"')

    def test_legacy_dev_dependency_spelling_cannot_bypass_boundary(self):
        self.assert_forbidden('domain', 'dev_dependencies', 'serde="1"')

    def test_target_legacy_build_dependency_is_checked(self):
        self.assert_forbidden('domain', 'target.\'cfg(windows)\'.build_dependencies', 'cc="1"')

    def test_target_normal_dependency_is_checked(self):
        self.assert_forbidden('domain', 'target.\'cfg(windows)\'.dependencies', 'win={package="windows-sys",version="0.61"}')

    def test_target_dev_dependency_is_checked(self):
        self.assert_forbidden('application', 'target.\'cfg(unix)\'.dev-dependencies', 'hidden={package="harness-adapters",path="../adapters"}')

    def test_target_build_dependency_is_checked(self):
        self.assert_forbidden('domain', 'target.x86_64-apple-darwin.build-dependencies', 'cc="1"')

    def test_workspace_alias_resolves_actual_internal_package(self):
        with (self.root / 'Cargo.toml').open('a') as stream:
            stream.write('\n[workspace.dependencies]\nhidden={package="harness-adapters",path="crates/adapters"}\n')
        self.assert_forbidden('application', 'dependencies', 'hidden.workspace=true')

    def test_valid_workspace_inheritance_uses_root_relative_path(self):
        with (self.root / 'Cargo.toml').open('a') as stream:
            stream.write('\n[workspace.dependencies]\ndomain={package="harness-domain",path="crates/domain"}\n')
        self.append('application', '\n[dependencies]\ndomain.workspace=true\n')
        self.assertEqual(check_dependencies(self.root)['harness-application'], {'harness-domain'})

    def test_workspace_external_alias_and_optional_dependency_are_checked(self):
        with (self.root / 'Cargo.toml').open('a') as stream:
            stream.write('\n[workspace.dependencies]\nhidden={package="tokio",version="1"}\n')
        self.assert_forbidden('domain', 'dependencies', 'hidden={workspace=true,optional=true}')

    def test_missing_workspace_definition_fails_closed(self):
        self.assert_forbidden('adapters', 'dependencies', 'missing.workspace=true')

    def test_workspace_source_override_is_rejected(self):
        with (self.root / 'Cargo.toml').open('a') as stream:
            stream.write('\n[workspace.dependencies]\nharness-domain={path="crates/domain"}\n')
        self.assert_forbidden('application', 'dependencies', 'harness-domain={workspace=true,path="../adapters"}')

    def test_unknown_path_member_is_rejected(self):
        self.assert_forbidden('adapters', 'dependencies', 'outside={path="../../unreviewed"}')

    def test_internal_package_cannot_silently_resolve_to_registry(self):
        self.assert_forbidden('application', 'dependencies', 'harness-domain="0.1"')

    def test_protocol_cannot_pull_runtime(self):
        self.assert_forbidden('protocol', 'dependencies', 'tokio="1"')

    def test_implicit_build_script_in_core_is_rejected(self):
        (self.root / 'crates/domain/build.rs').write_text('fn main() {}')
        with self.assertRaisesRegex(ArchitectureError, 'build scripts'):
            check_dependencies(self.root)

    def test_explicit_build_script_in_core_is_rejected(self):
        self.append('application', 'build="custom.rs"\n')
        with self.assertRaisesRegex(ArchitectureError, 'build scripts'):
            check_dependencies(self.root)

    def test_new_crate_requires_explicit_architecture_policy(self):
        path = self.root / 'crates/new'
        path.mkdir()
        (path / 'Cargo.toml').write_text('[package]\nname="harness-new"\nversion="0.1.0"\n')
        with self.assertRaisesRegex(ArchitectureError, 'unregistered architectural member'):
            check_dependencies(self.root)


if __name__ == '__main__':
    unittest.main(verbosity=2)
