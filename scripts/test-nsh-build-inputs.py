#!/usr/bin/env python3
"""Exercise pure-Rust NSH 0.11 + paws-nsh build input resolution and verification."""
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from nsh_build_inputs import resolve_inputs, verify_source_identity


class SourceIdentityTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name) / 'Paws'
        self.runner = self.root / 'scripts/nsh-harmonyos-runner'
        self.ui = self.root / 'ui/rust'
        self.hm = Path(self.temporary.name) / 'nsh-platform-harmonyos-0.11.0'

        (self.runner).mkdir(parents=True)
        (self.runner / 'Cargo.toml').write_text('[package]\nname = "nsh-harmonyos-runner"\n')
        (self.runner / 'Cargo.lock').write_text('version = 4\n')

        (self.ui / 'src').mkdir(parents=True)
        (self.ui / 'Cargo.toml').write_text('[package]\nname = "paws-nsh"\n')
        (self.ui / 'Cargo.lock').write_text('version = 4\n')
        (self.ui / 'src/lib.rs').write_text('pub fn root() {}\n')

        (self.hm / 'arkts/src/main/ets').mkdir(parents=True)
        (self.hm / 'Cargo.toml').write_text('[package]\nname = "nsh-platform-harmonyos"\nversion = "0.11.0"\n')
        (self.hm / 'arkts/oh-package.json5').write_text('{"name": "@nsh/harmonyos", "version": "0.11.0"}\n')
        (self.hm / 'arkts/src/main/ets/NshHost.ets').write_text('export class NshSurface {}\n')

        self.core = Path(self.temporary.name) / 'nsh-core-0.11.0'
        self.core.mkdir()
        (self.core / 'Cargo.toml').write_text('[package]\nname = "nsh-core"\nversion = "0.11.0"\n')

        self.metadata = {
            'packages': [
                {
                    'name': 'nsh-platform-harmonyos',
                    'version': '0.11.0',
                    'source': 'git+https://github.com/huacnlee/nsh-platform-harmonyos.git?rev=2990a71d01c0099fdd52ffb559c2dec0d861d55f#2990a71d01c0099fdd52ffb559c2dec0d861d55f',
                    'manifest_path': str(self.hm / 'Cargo.toml'),
                },
                {
                    'name': 'nsh-core',
                    'version': '0.11.0',
                    'source': 'registry+https://github.com/rust-lang/crates.io-index',
                    'manifest_path': str(self.core / 'Cargo.toml'),
                },
                {
                    'name': 'paws-nsh',
                    'version': '2.0.0',
                    'source': None,
                    'manifest_path': str(self.ui / 'Cargo.toml'),
                },
            ]
        }
        self.env = patch.dict(os.environ, {}, clear=False)
        self.env.start()
        os.environ.pop('NSH_HARMONYOS_ROOT', None)
        self.addCleanup(self.env.stop)

    def resolve(self):
        with patch('nsh_build_inputs.cargo_metadata', return_value=self.metadata):
            return resolve_inputs(self.root)

    def test_unchanged_sources_reuse_and_missing_digests_fail_closed(self):
        before = self.resolve()
        self.assertEqual(before['format'], 'Paws-nsh-inputs-v2')
        self.assertEqual(before['hostModel'], 'pure-rust-nsh-0.11')
        self.assertEqual(before['harmonyosVersion'], '0.11.0')
        self.assertEqual(before['nshCoreVersion'], '0.11.0')
        self.assertEqual(before['nshRevision'], 'nsh-platform-harmonyos-0.11.0')
        verify_source_identity(before, self.resolve())

        corrupt = json.loads(json.dumps(before))
        del corrupt['pawsUi']['worktreeSha256']
        with self.assertRaisesRegex(ValueError, 'missing source digests'):
            verify_source_identity(corrupt, before)

        wrong_fmt = json.loads(json.dumps(before))
        wrong_fmt['format'] = 'legacy'
        with self.assertRaisesRegex(ValueError, 'unsupported format'):
            verify_source_identity(wrong_fmt, before)

    def test_ui_rust_and_runner_lock_changes_invalidate_identity(self):
        before = self.resolve()
        (self.ui / 'src/lib.rs').write_text('pub fn root() { let _ = 1; }\n')
        after_ui = self.resolve()
        self.assertNotEqual(before['pawsUi']['worktreeSha256'], after_ui['pawsUi']['worktreeSha256'])
        with self.assertRaisesRegex(ValueError, 'source inputs changed'):
            verify_source_identity(before, after_ui)

        (self.runner / 'Cargo.lock').write_text('version = 4\n# updated\n')
        after_lock = self.resolve()
        self.assertNotEqual(after_ui['runnerLockSha256'], after_lock['runnerLockSha256'])
        with self.assertRaisesRegex(ValueError, 'source inputs changed'):
            verify_source_identity(after_ui, after_lock)

    def test_arkts_edits_invalidate_while_oh_modules_and_target_are_ignored(self):
        before = self.resolve()
        ignored_dir = self.hm / 'arkts/oh_modules/pkg'
        ignored_dir.mkdir(parents=True)
        (ignored_dir / 'index.ets').write_text('generated\n')
        (self.hm / 'arkts/.DS_Store').write_bytes(b'mac')
        (self.hm / 'arkts/precompiled.so').write_bytes(b'so')
        (self.ui / 'target/debug').mkdir(parents=True)
        (self.ui / 'target/debug/out.o').write_bytes(b'obj')
        verify_source_identity(before, self.resolve())

        (self.hm / 'arkts/src/main/ets/NshHost.ets').write_text('export class NshSurface { modified = true; }\n')
        after = self.resolve()
        self.assertNotEqual(before['harmonyos']['arktsSha256'], after['harmonyos']['arktsSha256'])
        with self.assertRaisesRegex(ValueError, 'source inputs changed'):
            verify_source_identity(before, after)

    def test_mismatched_override_or_missing_arkts_manifest_fails_closed(self):
        other = Path(self.temporary.name) / 'other-hm'
        other.mkdir()
        with patch.dict(os.environ, {'NSH_HARMONYOS_ROOT': str(other)}):
            with self.assertRaisesRegex(ValueError, 'must match the resolved Cargo'):
                self.resolve()

        (self.hm / 'arkts/oh-package.json5').unlink()
        with self.assertRaisesRegex(ValueError, 'no arkts/oh-package.json5'):
            self.resolve()


if __name__ == '__main__':
    unittest.main()
