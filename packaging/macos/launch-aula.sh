#!/bin/bash
set -euo pipefail

macos=$(cd "$(dirname "$0")" && pwd -P)
resources=$(cd "$macos/../Resources" && pwd -P)

export PATH="$macos:$PATH"
export GDK_BACKEND=macos
export GSETTINGS_SCHEMA_DIR="$resources/share/glib-2.0/schemas"
export XDG_DATA_DIRS="$resources/share"

shopt -s nullglob
loaders=("$resources/loaders/"*.so "$resources/loaders/"*.dylib)
if (( ${#loaders[@]} )); then
  cache_dir="$HOME/Library/Caches/dev.expressa.aula"
  mkdir -p "$cache_dir"
  cache_key=$(printf '%s' "$resources" | shasum -a 256 | cut -d ' ' -f 1)
  cache_file=$(mktemp "$cache_dir/loaders.XXXXXX")
  trap 'rm -f "$cache_file"' EXIT
  "$macos/gdk-pixbuf-query-loaders" "${loaders[@]}" > "$cache_file"
  export GDK_PIXBUF_MODULE_FILE="$cache_dir/$cache_key.cache"
  mv -f "$cache_file" "$GDK_PIXBUF_MODULE_FILE"
elif [[ -f "$resources/loaders.cache" ]]; then
  export GDK_PIXBUF_MODULE_FILE="$resources/loaders.cache"
fi

exec "$macos/expressa-aula" "$@"
