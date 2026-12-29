#!/bin/bash
# Run after empacotar-deb.sh, reusing the matching toolchain and Cargo caches.
set -euo pipefail
cd "$(dirname "$0")/../.."
version=${1:?use 24.04 ou 26.04}
[[ $version =~ ^[0-9]{2}\.[0-9]{2}$ ]]
docker run --rm --entrypoint bash \
    -v "$PWD:/src:ro" \
    -v expressa-cargo-registry:/usr/local/cargo/registry \
    -v expressa-cargo-git:/usr/local/cargo/git \
    -v "expressa-deb-target-$version:/build/target" \
    -e CARGO_TARGET_DIR=/build/target -e CARGO_PROFILE_TEST_DEBUG=0 \
    -e CARGO_BUILD_JOBS=3 -e CARGO_TERM_COLOR=never \
    "expressa-deb:$version" -euc '
        apt-get update -qq
        apt-get install -yqq --no-install-recommends xvfb xauth dbus-daemon fonts-dejavu-core
        pkg-config --modversion gtk4 libadwaita-1 gtksourceview-5
        xvfb-run -a -s "-screen 0 1920x1080x24" dbus-run-session -- \
            env GDK_BACKEND=x11 GSK_RENDERER=cairo GTK_A11Y=none \
            cargo test -p expressa-aula --locked -- --test-threads=1 --nocapture
    '
