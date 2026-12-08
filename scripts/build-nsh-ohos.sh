#!/usr/bin/env sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
. "$ROOT_DIR/scripts/ohos-env.sh"

NSH_PROFILE=${NSH_PROFILE:-${NATIVE_PROFILE:-release}}
case "$NSH_PROFILE" in
  debug|release) ;;
  *) echo 'NSH_PROFILE must be debug or release' >&2; exit 2 ;;
esac

NSH_RUNNER="$ROOT_DIR/scripts/nsh-harmonyos-runner"
NSH_OUTPUT="${NSH_SDK_OUTPUT:-$ROOT_DIR/dist/nsh-sdk/$NSH_PROFILE}"
NSH_TARGET="${NSH_TARGET_DIR:-$ROOT_DIR/target/nsh}"
case "$NSH_TARGET" in /*) ;; *) NSH_TARGET="$ROOT_DIR/$NSH_TARGET" ;; esac
export CARGO_TARGET_DIR="$NSH_TARGET"

mkdir -p "$NSH_OUTPUT"
if [ "${NSH_REUSE_SDK:-0}" != 1 ]; then
  cargo fetch --manifest-path "$NSH_RUNNER/Cargo.toml" --locked --target aarch64-unknown-linux-ohos
fi

NSH_INPUTS=$(mktemp "$NSH_OUTPUT/source-inputs.XXXXXX")
trap 'rm -f "$NSH_INPUTS"' EXIT HUP INT TERM
python3 "$ROOT_DIR/scripts/nsh_build_inputs.py" > "$NSH_INPUTS"
NSH_HARMONYOS_ROOT=${NSH_HARMONYOS_ROOT:-$(python3 "$ROOT_DIR/scripts/nsh_build_inputs.py" --field harmonyosRoot)}
export NSH_HARMONYOS_ROOT

if [ "${NSH_REUSE_SDK:-0}" = 1 ]; then
  python3 - "$ROOT_DIR/scripts" "$NSH_OUTPUT/source-inputs.json" "$NSH_INPUTS" <<'PY_REUSE'
import json, sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
from nsh_build_inputs import verify_source_identity
recorded, current = [json.loads(Path(path).read_text()) for path in sys.argv[2:4]]
try:
    verify_source_identity(recorded, current)
except ValueError as error:
    raise SystemExit(str(error)) from None
PY_REUSE
else
  cd "$NSH_RUNNER"
  rm -f "$NSH_OUTPUT/arm64-v8a/libnsh_platform_harmonyos.so" "$NSH_OUTPUT/index.d.ts"
  if [ "$NSH_PROFILE" = release ]; then
    "${OHRS:-ohrs}" build -a aarch --release --dist "$NSH_OUTPUT" --target-dir "$NSH_TARGET" -- --locked --offline
  else
    "${OHRS:-ohrs}" build -a aarch --dist "$NSH_OUTPUT" --target-dir "$NSH_TARGET" -- --locked --offline
  fi
  NSH_INDEX_DTS="$NSH_HARMONYOS_ROOT/arkts/src/main/cpp/types/libnsh_platform_harmonyos/Index.d.ts"
  cp "$NSH_INDEX_DTS" "$NSH_OUTPUT/index.d.ts"
fi

test -s "$NSH_OUTPUT/arm64-v8a/libnsh_platform_harmonyos.so" || { echo 'NSH native build produced no library' >&2; exit 1; }
test -s "$NSH_OUTPUT/index.d.ts" || { echo 'NSH native build produced no declarations' >&2; exit 1; }

python3 - "$ROOT_DIR/scripts" "$NSH_INPUTS" "$NSH_OUTPUT/source-inputs.json" <<'PY_ATTEST'
import json, sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
from nsh_build_inputs import resolve_inputs, verify_source_identity
inputs = json.loads(Path(sys.argv[2]).read_text())
verify_source_identity(inputs, resolve_inputs())
Path(sys.argv[3]).write_text(json.dumps(inputs, indent=2) + '\n')
PY_ATTEST

cd "$ROOT_DIR"
mkdir -p target/ohos entry/src/main/cpp/types/libnsh_platform_harmonyos entry/libs/arm64-v8a
rm -f "$ROOT_DIR/entry/libs/arm64-v8a/libnsh_platform_ohos.so"
rm -f "$ROOT_DIR/entry/src/main/resources/rawfile/paws.bundle.js"
rm -rf "$ROOT_DIR/entry/src/main/resources/rawfile/assets"
cp "$NSH_OUTPUT/arm64-v8a/libnsh_platform_harmonyos.so" "$ROOT_DIR/entry/libs/arm64-v8a/libnsh_platform_harmonyos.so"
cp "$NSH_OUTPUT/index.d.ts" "$ROOT_DIR/entry/src/main/cpp/types/libnsh_platform_harmonyos/Index.d.ts"
cp "$NSH_OUTPUT/source-inputs.json" "$ROOT_DIR/target/ohos/nsh-source-inputs.json"
python3 "$ROOT_DIR/scripts/prepare-nsh-arkts.py"
ohpm install --all
