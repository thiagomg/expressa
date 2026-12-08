#!/bin/bash
# Gera o pacote nativo da Expressa a partir da árvore local.
set -euo pipefail

ROOT="$(cd -- "$(dirname -- "$0")" && pwd)"

if ! command -v makepkg >/dev/null 2>&1; then
    echo "erro: precisa do makepkg no PATH" >&2
    exit 1
fi

mkdir -p "$ROOT/dist" "$ROOT/target/arch-pkg"
cd "$ROOT/packaging/arch"
export PKGDEST="$ROOT/dist"
export BUILDDIR="$ROOT/target/arch-pkg"
export PKGEXT=.pkg.tar.zst
exec makepkg --force "$@"
