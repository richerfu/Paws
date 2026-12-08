#!/usr/bin/env python3
"""Stage the matching pure-Rust @nsh/harmonyos ArkTS package and attest its files."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import sys

ROOT = Path(__file__).resolve().parents[1]
SCRIPTS = Path(__file__).resolve().parent
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

from nsh_build_inputs import resolve_inputs  # noqa: E402

SKIP_DIRS = {'build', '.hvigor', '.cxx', 'oh_modules', 'node_modules', '__pycache__', '.git', 'target'}


def _sha256_file(path):
    digest = hashlib.sha256()
    with path.open('rb') as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b''):
            digest.update(chunk)
    return digest.hexdigest()


def _copy_tree(source_root, staged_root):
    if staged_root.exists():
        shutil.rmtree(staged_root)
    staged_root.mkdir(parents=True, exist_ok=True)
    records = {}
    for directory, children, names in os.walk(source_root):
        current = Path(directory)
        children[:] = sorted(name for name in children if name not in SKIP_DIRS)
        rel_dir = current.relative_to(source_root)
        dest_dir = staged_root / rel_dir
        dest_dir.mkdir(parents=True, exist_ok=True)
        for name in sorted(names):
            if name == '.DS_Store' or name.endswith('.so'):
                continue
            src = current / name
            if src.is_symlink():
                raise ValueError(f'Refusing symlink in ArkTS dependency source: {src}')
            dst = dest_dir / name
            shutil.copy2(src, dst)
            rel_path = (rel_dir / name).as_posix()
            records[rel_path] = {
                'sourceSha256': _sha256_file(src),
                'stagedSha256': _sha256_file(dst),
            }
    return dict(sorted(records.items()))


def _tree_manifest_sha(records, field):
    digest = hashlib.sha256(b'Paws-ArkTS-staged-v3\0')
    for rel_path, entry in sorted(records.items()):
        digest.update(rel_path.encode('utf-8') + b'\0' + entry[field].encode('ascii') + b'\0')
    return digest.hexdigest()


def stage_arkts(root=ROOT):
    root = Path(root).resolve(strict=True)
    inputs = resolve_inputs(root)
    source_root = (Path(inputs['harmonyosRoot']) / 'arkts').resolve(strict=True)
    deps_root = root / 'target/ohos/arkts-deps'
    deps_root.mkdir(parents=True, exist_ok=True)
    for child in list(deps_root.iterdir()):
        if child.name != 'nsh':
            if child.is_dir() and not child.is_symlink():
                shutil.rmtree(child)
            else:
                child.unlink()
    staged_root = deps_root / 'nsh'
    files_record = _copy_tree(source_root, staged_root)
    manifest = {
        'format': 'Paws-matching-ArkTS-sources-v3',
        'harmonyos': inputs['harmonyos'],
        'packages': [
            {
                'name': '@nsh/harmonyos',
                'version': inputs['harmonyosVersion'],
                'sourceRoot': str(source_root),
                'stagedRoot': 'target/ohos/arkts-deps/nsh',
                'sourceSha256': _tree_manifest_sha(files_record, 'sourceSha256'),
                'stagedSha256': _tree_manifest_sha(files_record, 'stagedSha256'),
                'fileCount': len(files_record),
                'files': files_record,
            }
        ],
    }
    out_path = root / 'target/ohos/arkts-source-inputs.json'
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(manifest, indent=2) + '\n')
    return manifest


if __name__ == '__main__':
    stage_arkts()
