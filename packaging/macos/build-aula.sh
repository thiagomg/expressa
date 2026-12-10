#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/../.."

prefix="${MACPORTS_PREFIX:-/opt/local}"
export PATH="$prefix/bin:$PATH"
export PKG_CONFIG="$prefix/bin/pkg-config"
export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig:$prefix/share/pkgconfig"
unset PKG_CONFIG_PATH
export PROTOC="$prefix/bin/protoc"
export MACOSX_DEPLOYMENT_TARGET=12.0

if [[ ! -x "$PKG_CONFIG" || ! -x "$PROTOC" || ! -x "$prefix/bin/dylibbundler" ]] ||
  ! "$PKG_CONFIG" --exists 'gtk4 >= 4.10' 'gtksourceview-5 >= 5.4'; then
  cat >&2 <<'EOF'
Expressa Aula needs GTK and its build tools. Install MacPorts for your macOS
version from https://www.macports.org/install.php and run:
sudo /opt/local/bin/port install cairo +quartz -x11 pango +quartz -x11 \
  gtk4 +quartz -x11 gtksourceview5 +quartz -x11 pkgconfig protobuf3-cpp dylibbundler
EOF
  exit 1
fi
if [[ "$("$PKG_CONFIG" --variable=targets gtk4)" != *macos* ]]; then
  echo "GTK 4 must include the macOS backend. Install the MacPorts +quartz variant." >&2
  exit 1
fi

target_dir="$PWD/target"
cargo build --locked --release --target-dir "$target_dir" \
  -p expressa -p expressa-aula -p expressa-aula-server -p expressa-tutorial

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
install -m 0755 "$prefix/bin/gdk-pixbuf-query-loaders" "$macos/gdk-pixbuf-query-loaders"
bundle_args+=(-x "$macos/gdk-pixbuf-query-loaders")

ditto aula/ui/res "$resources/res"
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
for loader in "$loader_dir/"*.so "$loader_dir/"*.dylib; do
  bundled_loader="$resources/loaders/${loader##*/}"
  install -m 0755 "$loader" "$bundled_loader"
  bundle_args+=(-x "$bundled_loader")
done

"$prefix/bin/dylibbundler" -b -cd -ns -d "$frameworks" \
  -p '@executable_path/../Frameworks/' -i /System/Library/ \
  -s "$prefix/lib" "${bundle_args[@]}"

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
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF
plutil -lint "$app/Contents/Info.plist"

native_files=("$frameworks/"*.dylib "$resources/loaders/"*.so "$resources/loaders/"*.dylib)
for executable in "${executables[@]}" gdk-pixbuf-query-loaders; do
  native_files+=("$macos/$executable")
done
for native in "${native_files[@]}"; do
  if ! otool -L "$native" | awk '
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
  if ! otool -l "$native" | awk '
    $1 == "cmd" { legacy = $2 == "LC_VERSION_MIN_MACOSX" }
    $1 == "minos" || (legacy && $1 == "version") {
      split($2, version, ".")
      if (version[1] > 12 || (version[1] == 12 && (version[2] > 0 || version[3] > 0)))
        bad = 1
    }
    END { exit bad }
  '; then
    echo "$native requires a macOS version newer than 12.0" >&2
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
