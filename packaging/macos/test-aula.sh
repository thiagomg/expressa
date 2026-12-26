#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
: "${CONDA_PREFIX:?Run mise exec -- pixi run test-macos}"
export PKG_CONFIG="$CONDA_PREFIX/bin/pkg-config"
export PKG_CONFIG_LIBDIR="$CONDA_PREFIX/lib/pkgconfig:$CONDA_PREFIX/share/pkgconfig"
unset PKG_CONFIG_PATH
export PROTOC="$CONDA_PREFIX/bin/protoc"
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-12.0}"
export RUSTFLAGS="${RUSTFLAGS:-} -Clink-arg=-Wl,-rpath,$CONDA_PREFIX/lib"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# Select the AppKit entry point only for the test executable.
cargo rustc --locked --release --tests -p expressa-aula --message-format=json-render-diagnostics -- \
  -C opt-level=0 -C link-arg=-Wl,-e,_aula_test_main > "$tmp/build.json"
binary=$(python3 - "$tmp/build.json" <<'PY'
import json, sys
with open(sys.argv[1]) as source:
    [binary] = [item["executable"] for item in map(json.loads, source)
                if item.get("executable") and item["profile"]["test"]]
print(binary)
PY
)
export GDK_BACKEND=macos XDG_DATA_DIRS="$CONDA_PREFIX/share" GSETTINGS_SCHEMA_DIR="$tmp"
glib-compile-schemas --targetdir="$tmp" "$CONDA_PREFIX/share/glib-2.0/schemas"
export XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" XDG_CACHE_HOME="$tmp/cache"
"$binary" --test-threads=1 "$@"
