#!/bin/bash
# Run in a logged-in macOS session. Exercise only the temporary copy.
set -euo pipefail
cd "$(dirname "$0")/../.."
source_app=${1:-target/macos-build/Expressa Aula.app}
tmp=$(mktemp -d)
pid=
cleanup() {
  if [[ -n "$pid" ]]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  fi
  rm -rf "$tmp"
}
trap cleanup EXIT
app="$tmp/Expressa Aula.app"
ditto "$source_app" "$app"
cd "$tmp"
codesign --verify --deep --strict "$app"
plutil -lint "$app/Contents/Info.plist"
bin="$app/Contents/MacOS"
for exe in launch-aula expressa-aula expressa-aula-server expressa-tutorial expressa expressa-grafico lep-exec; do
  test -x "$bin/$exe"
done
test -s "$bin/share/glib-2.0/schemas/gschemas.compiled"
test -s "$bin/docs/manual.md"
test -d "$bin/res/styles"
test -d "$bin/exemplos"
mkdir -p config/expressa-aula projeto
printf 'escreva(42)\n' > projeto/aula.lep
printf 'pasta=%s/projeto\narquivo=aula.lep\nexemplos_perguntados=true\n' "$tmp" > config/expressa-aula/prefs
clean=(env -i HOME="$tmp" PATH=/usr/bin:/bin LANG=pt_BR.UTF-8
  XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" XDG_CACHE_HOME="$tmp/cache")
"${clean[@]}" "$bin/launch-aula" --version
test "$("${clean[@]}" "$bin/expressa" projeto/aula.lep)" = 42
"${clean[@]}" "$bin/launch-aula" &
pid=$!
# Query only window dimensions for our PID. No screen capture or keystrokes.
clang -x objective-c -fobjc-arc -framework Foundation -framework CoreGraphics -o check-window - <<'OBJC'
#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>
#include <signal.h>
#include <unistd.h>

int main(int argc, char **argv) {
    pid_t pid = atoi(argv[1]);
    for (int i = 0; i < 40 && kill(pid, 0) == 0; i++) {
        @autoreleasepool {
            NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(
                kCGWindowListOptionOnScreenOnly, kCGNullWindowID));
            for (NSDictionary *window in windows) {
                if ([window[(id)kCGWindowOwnerPID] intValue] != pid ||
                    [window[(id)kCGWindowLayer] intValue] != 0) continue;
                NSDictionary *bounds = window[(id)kCGWindowBounds];
                int w = [bounds[@"Width"] intValue], h = [bounds[@"Height"] intValue];
                if (w >= 500 && h >= 300) {
                    printf("Janela da Aula visível (%d × %d)\n", w, h);
                    return 0;
                }
            }
        }
        usleep(250000);
    }
    fprintf(stderr, "Janela da Aula não encontrada\n");
    return 1;
}
OBJC
./check-window "$pid"
