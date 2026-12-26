#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/../.."

if [[ ${1:-} == --pixi ]]; then
  : "${CONDA_PREFIX:?Run this build with mise exec -- pixi run package-macos}"
  prefix="$CONDA_PREFIX"
  bundle_libraries=false
else
  prefix="${MACPORTS_PREFIX:-/opt/local}"
  bundle_libraries=true
fi
export PATH="$prefix/bin:$PATH"
export PKG_CONFIG="$prefix/bin/pkg-config"
export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig:$prefix/share/pkgconfig"
unset PKG_CONFIG_PATH
export PROTOC="$prefix/bin/protoc"
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-12.0}"
if [[ ! "$MACOSX_DEPLOYMENT_TARGET" =~ ^[0-9]+\.[0-9]+(\.[0-9]+)?$ ]]; then
  echo "Invalid MACOSX_DEPLOYMENT_TARGET: $MACOSX_DEPLOYMENT_TARGET" >&2
  exit 1
fi

if [[ ! -x "$PKG_CONFIG" || ! -x "$PROTOC" ]] ||
  ! "$PKG_CONFIG" --exists 'gtk4 >= 4.10' 'libadwaita-1 >= 1.4' 'gtksourceview-5 >= 5.4'; then
  echo "Expressa Aula needs pkg-config, protoc, GTK 4.10+, libadwaita 1.4+, and GtkSourceView 5.4+ in $prefix." >&2
  echo "For a local build, run mise exec -- pixi run package-macos." >&2
  exit 1
fi
if "$bundle_libraries" && [[ ! -x "$prefix/bin/dylibbundler" ]]; then
  echo "Install the MacPorts dylibbundler port to bundle the native libraries." >&2
  exit 1
fi
if [[ "$("$PKG_CONFIG" --variable=targets gtk4)" != *macos* ]]; then
  echo "GTK 4 must include the macOS backend. Install the MacPorts +quartz variant." >&2
  exit 1
fi

target_dir="$PWD/target"
(
  if ! "$bundle_libraries"; then
    # Finder starts the app and its GTK helpers outside the activated Pixi environment.
    separator=$'\x1f'
    if [[ ! ${CARGO_ENCODED_RUSTFLAGS+x} && -n ${RUSTFLAGS:-} ]]; then
      read -r -a rustflags <<< "$RUSTFLAGS"
      printf -v CARGO_ENCODED_RUSTFLAGS '%s\x1f' "${rustflags[@]}"
      CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS%$separator}"
    fi
    export CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS:+$CARGO_ENCODED_RUSTFLAGS$separator}-Clink-arg=-Wl,-rpath,$prefix/lib"
  fi
  cargo build --locked --release --target-dir "$target_dir" \
    -p expressa -p expressa-aula -p expressa-aula-server -p expressa-tutorial
)

output="$target_dir/macos-build"
mkdir -p "$output"
staging=$(mktemp -d "$output/aula.XXXXXX")
name="Expressa Aula.app"
app="$staging/$name"
final_app="$output/$name"
cleanup() {
  if [[ -e "$staging/previous.app" && ! -e "$final_app" ]]; then
    mv "$staging/previous.app" "$final_app"
  fi
  rm -rf "$staging"
}
trap cleanup EXIT

macos="$app/Contents/MacOS"
resources="$app/Contents/Resources"
frameworks="$app/Contents/Frameworks"
mkdir -p "$macos" "$resources/share" "$resources/docs" "$resources/loaders"

executables=(expressa-aula expressa-aula-server expressa-tutorial expressa expressa-grafico lep-exec)
bundle_args=()
for executable in "${executables[@]}"; do
  install -m 0755 "$target_dir/release/$executable" "$macos/$executable"
  bundle_args+=(-x "$macos/$executable")
done
install -m 0755 packaging/macos/launch-aula.sh "$macos/launch-aula"
if "$bundle_libraries"; then
  install -m 0755 "$prefix/bin/gdk-pixbuf-query-loaders" "$macos/gdk-pixbuf-query-loaders"
  bundle_args+=(-x "$macos/gdk-pixbuf-query-loaders")
fi

ditto aula/ui/res/styles "$resources/res/styles"
install -m 0644 res/expressa-2.icns "$resources/expressa-2.icns"
ditto exemplos "$resources/exemplos"
ditto docs/tutoriais "$resources/docs/tutoriais"
for doc in manual folha-de-consulta especificacao-linguagem clone tela_grafica; do
  install -m 0644 "docs/$doc.md" "$resources/docs/$doc.md"
done

for data in glib-2.0/schemas gtksourceview-5 icons; do
  ditto "$prefix/share/$data" "$resources/share/$data"
done
for data in res exemplos docs share; do
  ln -s "../Resources/$data" "$macos/$data"
done
find "$resources" -name .DS_Store -type f -delete

shopt -s nullglob
loader_dir=$("$PKG_CONFIG" --variable=gdk_pixbuf_moduledir gdk-pixbuf-2.0)
loaders=("$loader_dir/"*.so "$loader_dir/"*.dylib)
native_files=()
if "$bundle_libraries"; then
  for loader in "${loaders[@]}"; do
    bundled_loader="$resources/loaders/${loader##*/}"
    install -m 0755 "$loader" "$bundled_loader"
    bundle_args+=(-x "$bundled_loader")
  done

  "$prefix/bin/dylibbundler" -b -cd -ns -d "$frameworks" \
    -p '@executable_path/../Frameworks/' -i /System/Library/ \
    -s "$prefix/lib" "${bundle_args[@]}"
  native_files=("$frameworks/"*.dylib "$resources/loaders/"*.so "$resources/loaders/"*.dylib
    "$macos/gdk-pixbuf-query-loaders")
else
  "$prefix/bin/glib-compile-schemas" "$resources/share/glib-2.0/schemas"
  if (( ${#loaders[@]} )); then
    "$prefix/bin/gdk-pixbuf-query-loaders" "${loaders[@]}" > "$resources/loaders.cache"
  fi
fi

version=$(sed -En 's/^version = "([0-9]+\.[0-9]+\.[0-9]+)"$/\1/p' Cargo.toml | head -n 1)
test -n "$version"
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Expressa Aula</string>
  <key>CFBundleDisplayName</key><string>Expressa Aula</string>
  <key>CFBundleIdentifier</key><string>dev.expressa.aula</string>
  <key>CFBundleExecutable</key><string>launch-aula</string>
  <key>CFBundleIconFile</key><string>expressa-2.icns</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF
plutil -lint "$app/Contents/Info.plist"

for executable in "${executables[@]}"; do
  native_files+=("$macos/$executable")
done
for native in "${native_files[@]}"; do
  if "$bundle_libraries" && ! otool -L "$native" | awk '
    /\(compatibility version / &&
    !/^[[:space:]]+(@executable_path\/\.\.\/Frameworks\/|\/usr\/lib\/|\/System\/Library\/)/ {
      print "Unexpected library dependency:", $0
      bad = 1
    }
    END { exit bad }
  '; then
    echo "Cannot relocate $native" >&2
    exit 1
  fi
  if ! otool -l "$native" | awk -v target="$MACOSX_DEPLOYMENT_TARGET" '
    BEGIN { split(target, minimum, ".") }
    $1 == "cmd" { legacy = $2 == "LC_VERSION_MIN_MACOSX" }
    $1 == "minos" || (legacy && $1 == "version") {
      split($2, version, ".")
      for (i = 1; i <= 3; i++) {
        if (version[i] + 0 == minimum[i] + 0)
          continue
        if (version[i] + 0 > minimum[i] + 0)
          bad = 1
        break
      }
    }
    END { exit bad }
  '; then
    echo "$native requires a macOS version newer than $MACOSX_DEPLOYMENT_TARGET" >&2
    exit 1
  fi
  codesign --force --sign - "$native"
done
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

if [[ -e "$final_app" ]]; then
  mv "$final_app" "$staging/previous.app"
fi
mv "$app" "$final_app"
printf '\nApp bundle: %s\n' "$final_app"
