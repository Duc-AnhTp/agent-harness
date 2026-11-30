"""Reject tracked Gitlinks: this workspace has no supported submodules."""
import argparse
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def git_output(root, *args):
    return subprocess.check_output(['git', '-C', str(root), *args], stderr=subprocess.PIPE)


def tracked_gitlinks(root):
    root = Path(root).resolve()
    top = Path(os.fsdecode(git_output(root, 'rev-parse', '--show-toplevel')).rstrip('\r\n')).resolve()
    if top != root:
        raise ValueError(f'expected repository root {root}, got {top}')
    links = []
    for record in git_output(root, 'ls-files', '--stage', '-z').split(b'\0'):
        if record:
            metadata, path = record.split(b'\t', 1)
            if metadata.split(b' ', 1)[0] == b'160000':
                links.append(os.fsdecode(path))
    return sorted(set(links))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=ROOT)
    args = parser.parse_args()
    try:
        links = tracked_gitlinks(args.root)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f'FAIL: cannot inspect repository index: {error}', file=sys.stderr)
        return 1
    if links:
        print(f'FAIL: {len(links)} unsupported Gitlink(s) in the index:', file=sys.stderr)
        for path in links:
            print(f'  {path!r}', file=sys.stderr)
        print('Remove unintended fixture Gitlinks from the index; keep reviewed evidence separately.', file=sys.stderr)
        return 1
    print('PASS: no unsupported Gitlinks in the repository index')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
