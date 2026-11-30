"""Exercise the hygiene guard against actual disposable Git indexes."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from check_repository_hygiene import tracked_gitlinks

GUARD = Path(__file__).with_name('check_repository_hygiene.py')


class RepositoryHygieneTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.git('init', '--quiet')

    def git(self, *args):
        return subprocess.check_output(['git', '-C', str(self.root), *args], stderr=subprocess.PIPE)

    def guard(self, root=None):
        return subprocess.run([sys.executable, str(GUARD), '--root', str(root or self.root)],
                              capture_output=True, text=True, check=False)

    def test_regular_file_passes(self):
        (self.root / 'receipt.json').write_text('{}', encoding='utf-8')
        self.git('add', 'receipt.json')
        self.assertEqual(tracked_gitlinks(self.root), [])
        self.assertEqual(self.guard().returncode, 0)

    def test_gitlink_fails_even_without_submodule_metadata(self):
        path = '.audit/fixture with space/repository'
        oid = '1' * 40
        self.git('update-index', '--add', '--cacheinfo', f'160000,{oid},{path}')
        self.assertEqual(tracked_gitlinks(self.root), [path])
        failure = self.guard()
        self.assertEqual(failure.returncode, 1)
        self.assertIn(path, failure.stderr)
        self.git('update-index', '--force-remove', path)
        self.assertEqual(self.guard().returncode, 0)

    def test_missing_repository_fails_closed(self):
        with tempfile.TemporaryDirectory() as outside:
            self.assertEqual(self.guard(Path(outside)).returncode, 1)

    def test_subdirectory_is_not_repository_root(self):
        child = self.root / 'nested'
        child.mkdir()
        self.assertEqual(self.guard(child).returncode, 1)

    def test_ignore_new_audit_outputs_keeps_tracked_receipt(self):
        audit = self.root / '.audit'
        audit.mkdir()
        (audit / 'history.json').write_text('{}', encoding='utf-8')
        self.git('add', '.audit/history.json')
        (self.root / '.gitignore').write_text('/.audit/\n', encoding='utf-8')
        (audit / 'generated.json').write_text('{}', encoding='utf-8')
        self.git('add', '.')
        paths = self.git('ls-files', '-z').split(b'\0')
        self.assertIn(b'.audit/history.json', paths)
        self.assertNotIn(b'.audit/generated.json', paths)


if __name__ == '__main__':
    unittest.main()
