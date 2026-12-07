#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")"

case "${1:-}:$#" in
  :0) build_aula=false ;;
  --aula:1) build_aula=true ;;
  *) echo "Usage: $0 [--aula]" >&2; exit 2 ;;
esac

if [[ "$(uname -s)" != Darwin ]]; then
  echo "This script requires macOS." >&2
  exit 1
fi

if ! command -v cargo >/dev/null; then
  echo 'Install Rust with rustup and make sure cargo is on PATH.' >&2
  exit 1
fi

if ! xcrun --find clang >/dev/null 2>&1; then
  echo 'Install the Apple Command Line Tools with xcode-select --install.' >&2
  exit 1
fi

build_dir="$PWD/target/macos-build"
cmake_release=cmake-3.31.12-macos-universal
cmake_dir="$build_dir/$cmake_release"
cmake_bin="$cmake_dir/CMake.app/Contents/bin"
cmake_sha256=799af7fd545db9bf1b9cfe72f8095880e727a2d4e0df0e3dffc3bc7b95c2d3b0
texted_root="$build_dir/texted"
mkdir -p "$build_dir"

if [[ ! -x "$cmake_bin/cmake" ]]; then
  download_dir=$(mktemp -d "$build_dir/cmake-download.XXXXXX")
  trap 'rm -rf "$download_dir"' EXIT
  archive="$download_dir/$cmake_release.tar.gz"
  curl --fail --location --silent --show-error --retry 3 \
    "https://github.com/Kitware/CMake/releases/download/v3.31.12/$cmake_release.tar.gz" \
    --output "$archive"
  printf '%s  %s\n' "$cmake_sha256" "$archive" | LC_ALL=C shasum -a 256 -c -
  LC_ALL=C tar -xzf "$archive" -C "$download_dir"
  mv -n "$download_dir/$cmake_release" "$build_dir/"
fi

export PATH="$cmake_bin:$PATH"
if "$build_aula"; then
  exec ./packaging/macos/build-aula.sh
fi

cargo build --locked -p expressa --release
cargo install --locked --version 1.2.1 --root "$texted_root" texted

printf '\nExpressa binaries are in %s\n' "$PWD/target/release"
printf 'Texted binaries are in %s\n' "$texted_root/bin"
