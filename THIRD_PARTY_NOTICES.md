# Third-party components

The native interface uses [Native Shell](https://github.com/longbridge/nsh).
`ui/nsh/theme.json` and `ui/nsh/src/finishes.json` are adapted from its
`examples/nsh-gallery-ui` at local revision `e10ae2c47b3d711c67485ed49f6b76633ebebd93`.
The upstream Apache License 2.0 text is included at
[LICENSES/nsh/LICENSE-APACHE](LICENSES/nsh/LICENSE-APACHE). The build records
also fingerprint local SDK and native-binding changes.

Paws packages Mihomo, sing-box, and meow-rs as independent proxy engines for
HarmonyOS. The About page lists their packaged versions, source revisions, and
license links; these are not claims about the latest upstream releases.

- FlClash OpenHarmony core bridge (`vendor/mihomo-bridge`): GPL-3.0.
- Mihomo 1.10.0 (the version declared by `constant/version.go` in the pinned
  [FlClash source fork](https://github.com/chen08209/Clash.Meta/tree/8597778c7df410ebe88c57e59eaab32d203156df),
  commit `8597778c7df410ebe88c57e59eaab32d203156df` with
  `patches/mihomo-openharmony.patch` and `patches/mihomo-paws-management.patch`):
  [GPL-3.0](https://github.com/chen08209/Clash.Meta/blob/8597778c7df410ebe88c57e59eaab32d203156df/LICENSE).
- The unmodified upstream license text is included at
  [LICENSES/mihomo/LICENSE](LICENSES/mihomo/LICENSE).
- The packaged `libclash.so` is compiled via `scripts/build-mihomo-ohos.sh` from `vendor/mihomo-bridge` and commit `8597778c` (2026-10-01).

The bridge sources, adaptation patches, and complete upstream license texts are
included in this repository. The pinned upstream source links and build
instructions identify the corresponding engine sources. When redistributing a
HAP containing these libraries, distribute the
matching source and GPL-3.0 notices with it.

Paws also packages an independent sing-box engine for comparative and
advanced-protocol use.

- [sing-box 1.13.21](https://github.com/SagerNet/sing-box/tree/628cb31ffa79cffffd34c2f9cde6cae044e4fc12),
  commit `628cb31f`,
  [GPL-3.0-or-later](https://github.com/SagerNet/sing-box/blob/628cb31ffa79cffffd34c2f9cde6cae044e4fc12/LICENSE).
- The unmodified upstream copyright, license notice, and additional
  naming/association notice are included at
  [LICENSES/sing-box/LICENSE](LICENSES/sing-box/LICENSE). The complete GNU GPL v3
  text is included at [LICENSES/sing-box/COPYING](LICENSES/sing-box/COPYING).
- OpenHarmony Go bridge source: `vendor/sing-box-bridge/main.go`.
- The packaged `libsingbox.so` is compiled for `openharmony/arm64` with the
  [go-patch v1.27.3](https://github.com/openharmony-command-package/go-patch/releases/tag/v1.27.3) toolchain and the DevEco OpenHarmony clang/sysroot.

Paws consumes the precompiled go-patch distribution without modifying Go or
gVisor sources. The pinned release and archive checksums are recorded in
`scripts/go-ohos-toolchain.json`. Go retains its upstream BSD-style license;
source and port attribution are available in the distribution and its
[repository](https://github.com/openharmony-command-package/go-patch).
See `docs/native-engines-build.md` for source revisions and build commands.

Redistribution of a HAP containing `libsingbox.so` must include the matching
sing-box source, bridge source, and GPL-3.0-or-later license notice.

The Rust native engine uses unmodified [meow-rs `v0.34.1`
(`5ace53975cb654b8d26b7359bbe7390cb2c7ef61`)](https://github.com/meow-rs/meow-rs/commit/5ace53975cb654b8d26b7359bbe7390cb2c7ef61)
under the MIT license, reported as `0.34.1`. All former meow-rs vendor copies and
Cargo patches have been removed; see [vendor/README.md](vendor/README.md).
The GeoSite category decoder in `paws_engine_go` is adapted from meow-rs.
Its original MIT notice is included at
[LICENSES/meow-rs/LICENSE](LICENSES/meow-rs/LICENSE).

The sing-box bridge additionally includes `physical_network.go`, `obfs_plugin.go`,
`trace.go`, and `httpobfs/conn.go`; the required upstream handshake change is
`patches/sing-box-http-obfs-handshake.patch`. Rebuilding requires applying that
patch, as enforced by `scripts/build-sing-box-ohos.sh`.

Profile override scripts use the QuickJS runtime bundled with the
[quickjs-jit](https://crates.io/crates/quickjs-jit/0.15.3) Rust bindings.
The [QuickJS license](LICENSES/quickjs/LICENSE-quickjs) and
[Rust bindings license](LICENSES/quickjs/LICENSE-rquickjs) are included.

NSH Editor's JavaScript highlighting uses syntect, two-face and Oniguruma.
[The dependency notices](LICENSES/nsh-editor) include the Rust bindings.
The syntax definitions have [separate acknowledgements for two-face 0.4.5](https://github.com/CosmicHorrorDev/two-face/blob/v0.4.5/generated/acknowledgements_full.md).
Copyright (c) 2018-2021 bat-developers. The bat project is available under
either the MIT License or the Apache License 2.0.
