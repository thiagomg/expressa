#!/bin/bash
# Only mount the package and the test, never the checkout. An optional
# pre-migration executable runs against the same installed data and libraries.
set -euo pipefail
cd "$(dirname "$0")/../.."
version=${1:?use 24.04 ou 26.04}
[[ $version =~ ^[0-9]{2}\.[0-9]{2}$ ]]
release=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
deb="$PWD/dist/expressa_${release}-1~ubuntu${version}_amd64.deb"
test -f "$deb"
mounts=()
if [[ -n ${2:-} ]]; then
    test -x "$2"
    mounts+=(-v "$(realpath "$2"):/baseline:ro")
fi
docker run --rm -e DEBIAN_FRONTEND=noninteractive \
    -e "CYCLES=${CYCLES:-5}" "${mounts[@]}" \
    -v "$deb:/expressa.deb:ro" -v "$PWD/packaging/deb/smoke-ui.sh:/smoke-ui.sh:ro" \
    "ubuntu:$version" bash -euc '
        apt-get update -qq
        apt-get install -y --no-install-recommends /expressa.deb
        dpkg-query -W expressa libadwaita-1-0 libgtk-4-1 libgtksourceview-5-0
        apt-get install -y --no-install-recommends xvfb xauth xdotool dbus-daemon fonts-dejavu-core
        test ! -e /src
        if command -v cambalache; then exit 1; fi
        cd /tmp
        export GDK_BACKEND=x11 GSK_RENDERER=cairo GTK_A11Y=none
        xvfb-run -a -s "-screen 0 1920x1080x24" dbus-run-session -- bash /smoke-ui.sh
    '
