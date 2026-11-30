#!/bin/sh
# Gera .deb da Expressa (interpretador, gráficos e Aula) com Docker.
#
# Na raiz do repositório:
#   ./empacotar-deb.sh 24.04        só uma versão
#   ./empacotar-deb.sh 26.10        outra versão com imagem oficial no Docker
#   ./empacotar-deb.sh 24.04 26.04  as duas, nesta ordem
#
# Os pacotes saem em dist/expressa_<versão>-1~ubuntu<YY.MM>_<arch>.deb
# Cada Ubuntu usa um volume de target próprio (glibc/GTK diferentes).
# Compila com cargo --release, ou CARGO_PROFILE=release-lto (a pipeline
# do GitHub usa release-lto).
set -eu

ROOT="$(CDPATH= cd -- "$(dirname "$0")" && pwd)"
cd "$ROOT"

if ! command -v docker >/dev/null 2>&1; then
    echo "erro: precisa do Docker no PATH" >&2
    exit 1
fi

if [ "$#" -eq 0 ]; then
    echo "erro: Ao menos uma versão do Ubuntu é obrigatória."
    echo "E.g. ./empacotar-deb.sh 24.04 26.04"
    exit 1
fi

for ver in "$@"; do
    case "$ver" in
        [0-9][0-9].0[1-9]|[0-9][0-9].1[0-2]) ;;
        *)
            echo "erro: versão do Ubuntu inválida: '$ver' (use AA.MM, ex.: 26.10)" >&2
            exit 1
            ;;
    esac
done

mkdir -p "$ROOT/dist"
IMAGE_BASE="expressa-deb"

for ver in "$@"; do
    image="${IMAGE_BASE}:${ver}"
    echo "=== imagem Docker Ubuntu ${ver} ==="
    docker build \
        --build-arg "UBUNTU_VERSION=${ver}" \
        -t "$image" \
        -f "$ROOT/packaging/deb/Dockerfile" \
        "$ROOT/packaging/deb"

    echo "=== compilando e empacotando Ubuntu ${ver} ==="
    docker run --rm \
        --network=host \
        -e CARGO_TARGET_DIR=/build/target \
        -e CARGO_HOME=/usr/local/cargo \
        -e "CARGO_PROFILE=${CARGO_PROFILE:-release}" \
        -e "HOST_UID=$(id -u)" \
        -e "HOST_GID=$(id -g)" \
        -v "$ROOT:/src:ro" \
        -v "$ROOT/dist:/out" \
        -v "expressa-cargo-registry:/usr/local/cargo/registry" \
        -v "expressa-cargo-git:/usr/local/cargo/git" \
        -v "expressa-deb-target-${ver}:/build/target" \
        "$image"
done

echo "pacotes em $ROOT/dist:"
ls -l "$ROOT/dist"/expressa_*.deb 2>/dev/null || ls -l "$ROOT/dist"
