"""Record the pure-Rust NSH SDK, HarmonyOS backend and Paws UI source inputs."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
RUNNER_DIR = ROOT / 'scripts/nsh-harmonyos-runner'
UI_RUST_DIR = ROOT / 'ui/rust'
GENERATED_DIRS = {'target', 'dist', 'build', 'oh_modules', 'node_modules', '.hvigor', '.cxx', '.nsh', '__pycache__', '.git'}


def _sha256_file(path):
    digest = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b''):
            digest.update(chunk)
    return digest.hexdigest()


def _tree_digest(root_dir, domain_label, *, ignore_names=GENERATED_DIRS, ignore_suffixes=()):
    root_dir = Path(root_dir).resolve(strict=True)
    files = []
    for directory, children, names in os.walk(root_dir):
        current = Path(directory)
        children[:] = sorted(name for name in children if name not in ignore_names)
        for name in sorted(names):
            if name == '.DS_Store' or any(name.endswith(suffix) for suffix in ignore_suffixes):
                continue
            files.append(current / name)
    digest = hashlib.sha256(domain_label)
    for filename in sorted(files):
        relative = os.fsencode(filename.relative_to(root_dir).as_posix())
        digest.update(len(relative).to_bytes(8, 'little') + relative)
        if filename.is_symlink():
            target = os.fsencode(os.readlink(filename))
            digest.update(b'L' + len(target).to_bytes(8, 'little') + target)
        else:
            digest.update(b'F' + filename.stat().st_size.to_bytes(8, 'little'))
            with filename.open('rb') as stream:
                for chunk in iter(lambda: stream.read(1 << 20), b''):
                    digest.update(chunk)
    return digest.hexdigest(), len(files)


def cargo_metadata(manifest_path):
    result = subprocess.run(
        [
            'cargo',
            'metadata',
            '--locked',
            '--offline',
            '--filter-platform',
            'aarch64-unknown-linux-ohos',
            '--format-version',
            '1',
            '--manifest-path',
            str(manifest_path),
        ],
        capture_output=True,
        text=True,
        timeout=120,
    )
    if result.returncode:
        raise ValueError(
            'Cannot resolve locked OHOS NSH dependencies; run cargo fetch --locked '
            '--target aarch64-unknown-linux-ohos for scripts/nsh-harmonyos-runner first: '
            + result.stderr[-2000:].strip()
        )
    return json.loads(result.stdout)


def _find_package(metadata, name):
    matches = [pkg for pkg in metadata.get('packages', []) if pkg.get('name') == name]
    if len(matches) != 1:
        raise ValueError(f'Cargo OHOS metadata must resolve exactly one package named {name!r}, found {len(matches)}')
    return matches[0]


def resolve_inputs(root=ROOT):
    root = Path(root).resolve(strict=True)
    runner_dir = root / 'scripts/nsh-harmonyos-runner'
    ui_rust_dir = root / 'ui/rust'
    meta = cargo_metadata(runner_dir / 'Cargo.toml')

    harmonyos_pkg = _find_package(meta, 'nsh-platform-harmonyos')
    resolved_harmonyos = Path(harmonyos_pkg['manifest_path']).resolve(strict=True).parent
    override = os.environ.get('NSH_HARMONYOS_ROOT')
    if override:
        harmonyos_root = Path(override).resolve(strict=True)
        if harmonyos_root != resolved_harmonyos:
            raise ValueError('NSH_HARMONYOS_ROOT must match the resolved Cargo nsh-platform-harmonyos crate directory')
    else:
        harmonyos_root = resolved_harmonyos

    arkts_dir = harmonyos_root / 'arkts'
    if not (arkts_dir / 'oh-package.json5').is_file():
        raise ValueError('Resolved nsh-platform-harmonyos crate has no arkts/oh-package.json5')

    nsh_core_pkg = _find_package(meta, 'nsh-core')
    paws_ui_pkg = _find_package(meta, 'paws-nsh')

    arkts_sha, arkts_count = _tree_digest(arkts_dir, b'Paws-NSH-ArkTS-v2\0', ignore_suffixes=('.so',))
    ui_sha, ui_count = _tree_digest(ui_rust_dir, b'Paws-UI-Rust-v1\0')
    runner_manifest_sha = _sha256_file(runner_dir / 'Cargo.toml')
    runner_lock_sha = _sha256_file(runner_dir / 'Cargo.lock')
    ui_lock_sha = _sha256_file(ui_rust_dir / 'Cargo.lock')
    harmonyos_manifest_sha = _sha256_file(harmonyos_root / 'Cargo.toml')

    harmonyos_info = {
        'name': harmonyos_pkg['name'],
        'version': harmonyos_pkg['version'],
        'source': harmonyos_pkg.get('source') or str(harmonyos_root),
        'manifestSha256': harmonyos_manifest_sha,
        'arktsSha256': arkts_sha,
        'arktsFileCount': arkts_count,
    }
    nsh_core_info = {
        'name': nsh_core_pkg['name'],
        'version': nsh_core_pkg['version'],
        'source': nsh_core_pkg.get('source') or str(Path(nsh_core_pkg['manifest_path']).resolve(strict=True).parent),
    }
    paws_ui_info = {
        'name': paws_ui_pkg['name'],
        'version': paws_ui_pkg['version'],
        'worktreeSha256': ui_sha,
        'fileCount': ui_count,
    }

    return {
        'format': 'Paws-nsh-inputs-v2',
        'hostModel': 'pure-rust-nsh-0.11',
        'harmonyosRoot': str(harmonyos_root),
        'harmonyosVersion': harmonyos_pkg['version'],
        'nshCoreVersion': nsh_core_pkg['version'],
        'nshRevision': f"nsh-platform-harmonyos-{harmonyos_pkg['version']}",
        'harmonyos': harmonyos_info,
        'nshCore': nsh_core_info,
        'pawsUi': paws_ui_info,
        'runnerManifestSha256': runner_manifest_sha,
        'runnerLockSha256': runner_lock_sha,
        'uiLockSha256': ui_lock_sha,
    }


def _is_sha256(value):
    return isinstance(value, str) and len(value) == 64 and all(c in '0123456789abcdef' for c in value)


def verify_source_identity(recorded, current):
    """Reject missing fingerprints and any change to NSH 0.11 or paws-nsh inputs."""
    if recorded.get('format') != 'Paws-nsh-inputs-v2' or recorded.get('hostModel') != 'pure-rust-nsh-0.11':
        raise ValueError('NSH SDK build record has an unsupported format; rebuild before reuse')
    digests = (
        recorded.get('harmonyos', {}).get('manifestSha256'),
        recorded.get('harmonyos', {}).get('arktsSha256'),
        recorded.get('pawsUi', {}).get('worktreeSha256'),
        recorded.get('runnerLockSha256'),
    )
    if not all(_is_sha256(digest) for digest in digests):
        raise ValueError('NSH SDK build record is missing source digests; rebuild before reuse')
    if {key: recorded.get(key) for key in current} != current:
        raise ValueError('NSH SDK or paws-nsh source inputs changed; rebuild before reuse')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--field', choices=('harmonyosRoot', 'harmonyosVersion', 'nshCoreVersion', 'nshRevision'))
    args = parser.parse_args()
    values = resolve_inputs()
    print(values[args.field] if args.field else json.dumps(values, indent=2))
