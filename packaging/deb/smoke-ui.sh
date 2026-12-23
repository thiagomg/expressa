#!/bin/bash
# Inside a disposable runtime container, on an isolated X server without a WM.
set -euo pipefail

wait_window() {
    # GTK may only publish the UTF-8 title in _NET_WM_NAME. Older xdotool
    # searches WM_NAME, so match the title returned by getwindowname instead.
    local id name deadline=$((SECONDS + 8))
    while (( SECONDS < deadline )); do
        for id in $(xdotool search --onlyvisible --name .); do
            name=$(xdotool getwindowname "$id" 2>/dev/null) || continue
            if [[ $name =~ $1 ]]; then
                echo "$id"
                return 0
            fi
        done
        sleep .03
    done
    echo "Janela não encontrada: $1" >&2
    xdotool search --onlyvisible --name . getwindowname %@ >&2 || true
    return 1
}

sample() {
    sleep .5
    awk -v n="$1" '/^Rss:|^Anonymous:/ {print n, $1, $2, $3}' "/proc/$pid/smaps_rollup"
}

exercise() {
    local binary=$1 theme=$2 pid main dialog deadline
    echo "Aula $binary tema=$theme"
    HOME=$(mktemp -d)
    export HOME
    mkdir -p "$HOME/.config/expressa-aula" "$HOME/projeto"
    printf 'escreva(1)\nescreva(2)\n' > "$HOME/projeto/aula.lep"
    printf 'pasta=%s/projeto\narquivo=aula.lep\nexemplos_perguntados=true\ntema=%s\n' \
        "$HOME" "$theme" > "$HOME/.config/expressa-aula/prefs"
    "$binary" &
    pid=$!
    main=$(wait_window '^aula.lep ')
    xdotool windowfocus --sync "$main"
    sample 0
    for ((i=1; i<=CYCLES; i++)); do
        xdotool key ctrl+n
        wait_window '^sem-titulo' >/dev/null
        xdotool key ctrl+g
        dialog=$(wait_window '^Ir para linha$')
        xdotool windowfocus --sync "$dialog" key 2 Return
        deadline=$((SECONDS + 5))
        while xdotool getwindowname "$dialog" >/dev/null 2>&1; do
            if (( SECONDS >= deadline )); then
                echo "Ctrl+G não fechou após Enter" >&2
                return 1
            fi
            sleep .02
        done
        xdotool windowfocus --sync "$main" key ctrl+w
        wait_window '^aula.lep ' >/dev/null
        if (( i % 10 == 0 || i == CYCLES )); then sample "$i"; fi
    done
    xdotool key ctrl+q
    timeout 10 tail --pid="$pid" -f /dev/null
    wait "$pid"
}

if [[ -x /baseline ]]; then exercise /baseline claro; fi
exercise /usr/bin/expressa-aula claro
exercise /usr/bin/expressa-aula escuro
