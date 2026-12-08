#!/bin/bash
# Populate a Linux package from already-built binaries.
set -euo pipefail

SRC="${1:?source tree required}"
BIN="${2:?binary directory required}"
ROOT="${3:?package root required}"

mkdir -p \
    "$ROOT/usr/bin" \
    "$ROOT/usr/share/expressa" \
    "$ROOT/usr/share/expressa-aula/language-specs" \
    "$ROOT/usr/share/expressa-aula/styles" \
    "$ROOT/usr/share/gtksourceview-5/language-specs" \
    "$ROOT/usr/share/gtksourceview-5/styles" \
    "$ROOT/usr/share/applications" \
    "$ROOT/usr/share/mime/packages" \
    "$ROOT/usr/share/icons/hicolor/256x256/apps" \
    "$ROOT/usr/share/pixmaps" \
    "$ROOT/usr/share/doc/expressa"

install -m0755 "$BIN/expressa" "$ROOT/usr/bin/expressa"
install -m0755 "$BIN/lep-exec" "$ROOT/usr/bin/lep-exec"
install -m0755 "$BIN/expressa-grafico" "$ROOT/usr/bin/expressa-grafico"
install -m0755 "$BIN/expressa-aula" "$ROOT/usr/bin/expressa-aula"
install -m0755 "$BIN/expressa-aula-server" "$ROOT/usr/bin/expressa-aula-server"
install -m0755 "$BIN/expressa-tutorial" "$ROOT/usr/bin/expressa-tutorial"

# Exercise the staged runner without the original source before packaging it.
SMOKE="$(mktemp -d)"
trap 'rm -rf "$SMOKE"' EXIT
printf 'escreva(42)\n' > "$SMOKE/smoke.lep"
"$ROOT/usr/bin/expressa" compilar "$SMOKE/smoke.lep"
rm "$SMOKE/smoke.lep"
if [[ "$("$ROOT/usr/bin/lep-exec" "$SMOKE/smoke.lepc")" != 42 ]]; then
    echo "erro: o runner lep-exec empacotado não produziu a saída esperada" >&2
    exit 1
fi

cp -a --no-preserve=ownership "$SRC/exemplos" "$ROOT/usr/share/expressa/exemplos"
mkdir -p "$ROOT/usr/share/expressa/docs"
cp -a --no-preserve=ownership "$SRC/docs/tutoriais" "$ROOT/usr/share/expressa/docs/tutoriais"
# Include the reference pages linked by the manual and specification too.
for doc in manual folha-de-consulta especificacao-linguagem clone tela_grafica; do
    install -m0644 "$SRC/docs/$doc.md" "$ROOT/usr/share/expressa/docs/$doc.md"
done
find "$ROOT/usr/share/expressa/exemplos" -type d -name saida -prune -exec rm -rf {} +
find "$ROOT/usr/share/expressa/exemplos" -name .expressa-grava -delete

install -m0644 "$SRC/aula/ui/res/language-specs/expressa.lang" \
    "$ROOT/usr/share/expressa-aula/language-specs/expressa.lang"
install -m0644 "$SRC/aula/ui/res/language-specs/expressa.lang" \
    "$ROOT/usr/share/gtksourceview-5/language-specs/expressa.lang"
install -m0644 "$SRC/aula/ui/res/styles/expressa-aula.xml" \
    "$ROOT/usr/share/expressa-aula/styles/expressa-aula.xml"
install -m0644 "$SRC/aula/ui/res/styles/expressa-aula-dark.xml" \
    "$ROOT/usr/share/expressa-aula/styles/expressa-aula-dark.xml"
install -m0644 "$SRC/aula/ui/res/styles/expressa-aula.xml" \
    "$ROOT/usr/share/gtksourceview-5/styles/expressa-aula.xml"
install -m0644 "$SRC/aula/ui/res/styles/expressa-aula-dark.xml" \
    "$ROOT/usr/share/gtksourceview-5/styles/expressa-aula-dark.xml"

# GTK's application ID is also its Wayland app_id and default window icon.
# Keep the desktop filename and icon name aligned so Plasma can match it.
install -m0644 "$SRC/packaging/deb/dev.expressa.aula.desktop" \
    "$ROOT/usr/share/applications/dev.expressa.aula.desktop"
install -m0644 "$SRC/packaging/deb/expressa.desktop" \
    "$ROOT/usr/share/applications/expressa.desktop"
install -m0644 "$SRC/packaging/deb/expressa-tutorial.desktop" \
    "$ROOT/usr/share/applications/expressa-tutorial.desktop"
install -m0644 "$SRC/packaging/deb/expressa-aula-server.desktop" \
    "$ROOT/usr/share/applications/expressa-aula-server.desktop"
install -m0644 "$SRC/packaging/deb/expressa.xml" \
    "$ROOT/usr/share/mime/packages/expressa.xml"
install -m0644 "$SRC/res/expressa-2.png" \
    "$ROOT/usr/share/icons/hicolor/256x256/apps/expressa.png"
install -m0644 "$SRC/res/expressa-2.png" \
    "$ROOT/usr/share/icons/hicolor/256x256/apps/dev.expressa.aula.png"
install -m0644 "$SRC/res/expressa-2.png" \
    "$ROOT/usr/share/pixmaps/expressa.png"

install -m0644 "$SRC/README.md" "$ROOT/usr/share/doc/expressa/README.md"
