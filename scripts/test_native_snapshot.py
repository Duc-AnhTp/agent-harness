"""Component tests for the independent frozen-tree reader, without a Rust binary."""
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import verify_native_run as oracle


@unittest.skipUnless(sys.platform.startswith('linux'), 'Linux descriptor-relative snapshot reader required')
class NativeSnapshotTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name) / 'candidate'
        self.root.mkdir()
        self.data = {'effect-count.txt': b'1', 'value.txt': b'42\n', 'nested/notes.txt': b'original'}
        for name, content in self.data.items():
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(content)
        self.manifest = {'schema_version': 1, 'collector': 'git-raw-object-and-native-byte-collector-v1',
                         'base': {'commit': 'a' * 40, 'tree': 'b' * 40}, 'files': [
                             {'path': name, 'sha256': oracle.sha256(content), 'bytes': len(content), 'executable': False}
                             for name, content in sorted(self.data.items())]}
        self.text = oracle.encoded(self.manifest).decode()
        self.digest = oracle.sha256(self.text.encode())

    def verify(self):
        return oracle.snapshot_bytes(self.root, self.text, self.digest)

    def test_unchanged_nested_tree_preserves_snapshot_contract(self):
        result = self.verify()
        self.assertEqual(result, {'manifest_sha256': self.digest, 'files': 3, 'entries': 4,
                                  'bytes': sum(map(len, self.data.values())), 'actual_value_sha256': oracle.VALUE_SHA256,
                                  'oracle_observed': True, 'base': self.manifest['base']})
        # A verification is a read, including repeated scans of the same tree.
        self.assertEqual(self.verify(), result)
        self.assertEqual({name: (self.root / name).read_bytes() for name in self.data}, self.data)

    def test_manifest_failure_precedes_filesystem_access(self):
        with patch.object(oracle.os, 'open', side_effect=AssertionError('unexpected filesystem access')):
            with self.assertRaisesRegex(oracle.VerificationError, 'manifest digest differs'):
                oracle.snapshot_bytes(self.root, self.text, '0' * 64)

    def test_fifo_substitution_is_rejected_without_a_blocking_open(self):
        actual_open = os.open
        injected = False

        def swap(path, flags, *args, **kwargs):
            nonlocal injected
            if path == 'value.txt' and kwargs.get('dir_fd') is not None:
                self.assertTrue(flags & os.O_NONBLOCK, 'refuse to inject FIFO into a blocking open')
                injected = True
                target = self.root / path
                target.unlink()
                os.mkfifo(target)
            return actual_open(path, flags, *args, **kwargs)

        with patch.object(oracle.os, 'open', side_effect=swap):
            with self.assertRaisesRegex(oracle.VerificationError, 'file changed while opening'):
                self.verify()
        self.assertTrue(injected)

    def test_directory_replacement_between_stat_and_open_is_rejected(self):
        actual_open = os.open
        injected = False

        def swap(path, flags, *args, **kwargs):
            nonlocal injected
            if path == 'nested' and kwargs.get('dir_fd') is not None and not injected:
                injected = True
                nested = self.root / path
                nested.rename(self.root.parent / 'retired')
                nested.mkdir()
                (nested / 'notes.txt').write_bytes(self.data['nested/notes.txt'])
            return actual_open(path, flags, *args, **kwargs)

        with patch.object(oracle.os, 'open', side_effect=swap):
            with self.assertRaisesRegex(oracle.VerificationError, 'directory changed while opening'):
                self.verify()
        self.assertTrue(injected)

    def change_after_hash(self, action, expected_error):
        actual_sha = oracle.sha256
        injected = False

        def mutate(data):
            nonlocal injected
            result = actual_sha(data)
            if data == self.data['value.txt'] and not injected:
                injected = True
                action()
            return result

        with patch.object(oracle, 'sha256', side_effect=mutate):
            with self.assertRaisesRegex(oracle.VerificationError, expected_error):
                self.verify()
        self.assertTrue(injected)

    def test_root_replacement_after_hashing_is_rejected(self):
        def replace_root():
            self.root.rename(self.root.parent / 'retired')
            self.root.mkdir()
            (self.root / 'value.txt').write_bytes(b'41\n')

        self.change_after_hash(replace_root, 'candidate (directory|root|tree) changed')

    def test_in_place_edit_after_hashing_is_rejected(self):
        self.change_after_hash(lambda: (self.root / 'value.txt').write_bytes(b'41\n'),
                               'tree changed after hashing')

    def test_executable_bit_change_after_hashing_is_rejected(self):
        self.change_after_hash(lambda: (self.root / 'value.txt').chmod(0o700),
                               'tree changed after hashing')

    def test_entry_added_after_hashing_is_rejected(self):
        self.change_after_hash(lambda: (self.root / 'new.txt').touch(),
                               'candidate (directory|tree) changed')

    def test_nested_edit_between_scans_is_rejected(self):
        actual_scan = oracle.scan_candidate

        def scan(root_fd, *, hash_files):
            result = actual_scan(root_fd, hash_files=hash_files)
            if hash_files:
                (self.root / 'nested' / 'notes.txt').write_bytes(b'modified')
            return result

        with patch.object(oracle, 'scan_candidate', side_effect=scan):
            with self.assertRaisesRegex(oracle.VerificationError, 'tree changed after hashing'):
                self.verify()

    def test_preexisting_special_file_is_rejected(self):
        (self.root / 'value.txt').unlink()
        os.mkfifo(self.root / 'value.txt')
        with self.assertRaisesRegex(oracle.VerificationError, 'symlink, hardlink, or special file'):
            self.verify()

    def test_total_byte_limit_is_checked_before_opening_an_excess_file(self):
        actual_open = os.open
        file_opens = []

        def track(path, flags, *args, **kwargs):
            if kwargs.get('dir_fd') is not None and not flags & os.O_DIRECTORY:
                file_opens.append(path)
            return actual_open(path, flags, *args, **kwargs)

        with patch.object(oracle, 'MAX_TREE_BYTES', 0), patch.object(oracle.os, 'open', side_effect=track):
            with self.assertRaisesRegex(oracle.VerificationError, 'aggregate limits exceeded'):
                self.verify()
        self.assertEqual(file_opens, [])


if __name__ == '__main__':
    unittest.main(verbosity=2)
