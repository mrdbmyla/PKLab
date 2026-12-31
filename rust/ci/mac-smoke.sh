set -Eeuo pipefail
trap 'echo "::error::mac-smoke.sh stopped at line $LINENO"' ERR
one_notice() {
  sed 's/%/%25/g' | awk 'NF {out = out $0 "%0A"} END {if (out) print "::notice::" out}'
}
machine="$(uname -m)"
case "$machine" in arm64 | x86_64) ;; *) echo "::error::Unknown Mac: $machine"; exit 1 ;; esac
as="${PKLAB_ARCH:-$machine}"
export PKLAB_PORT=8732 PKLAB_SILENT=1
export PKLAB_TEST_DATA_DIR="$(mktemp -d)"
if [ "$#" -eq 0 ]; then
  export PKLAB_RES_DIR="$GITHUB_WORKSPACE"
else
  unset PKLAB_RES_DIR
  export PKLAB_RETINA_PROBE=1
fi
export PKLAB_FRAME_PROBE=1
mkdir -p target
rustc --edition 2021 ci/palette.rs -o target/palette
target/palette
test -s target/Palette.nds || { echo "::error::Missing or empty handmade Palette.nds"; exit 1; }
mkdir -p "$PKLAB_TEST_DATA_DIR/roms"
cp target/Palette.nds "$PKLAB_TEST_DATA_DIR/roms/Palette.nds"
export PKLAB_TEST_SCRIPT="$PKLAB_TEST_DATA_DIR/play.js"
sed "s|PKLAB_TEST_ROM|$PKLAB_TEST_DATA_DIR/roms/Palette.nds|" ci/mac-play.js >"$PKLAB_TEST_SCRIPT"
export PKLAB_SOCIAL_CONFIG="$PKLAB_TEST_DATA_DIR/profile.json"
url=http://localhost:8732/pklab.html
if lsof -nP -iTCP:8732 -sTCP:LISTEN; then
  echo "::error::Test port is occupied"
  exit 1
fi
/usr/bin/arch "-$as" "${1:-target/debug/PKLab}" >"$PKLAB_TEST_DATA_DIR/app.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
for attempt in {1..60}; do
  if ! kill -0 "$pid" 2>/dev/null; then
    echo "::error::PKLab exited before serving its page"
    exit 1
  fi
  if curl -fs --max-time 2 "$url" -o "$PKLAB_TEST_DATA_DIR/page" && grep -iq '<!doctype html>' "$PKLAB_TEST_DATA_DIR/page"; then
    break
  fi
  sleep 1
done
grep -iq '<!doctype html>' "$PKLAB_TEST_DATA_DIR/page" || { echo "::error::No PKLab HTML on port 8732"; exit 1; }
lsof -nP -a -p "$pid" -iTCP:8732 -sTCP:LISTEN
for attempt in {1..30}; do
  if grep -Fq 'PKLab: WKWebView finished loading pklab.html' "$PKLAB_TEST_DATA_DIR/app.log"; then
    break
  fi
  sleep 1
done
grep -Fq 'PKLab: WKWebView finished loading pklab.html' "$PKLAB_TEST_DATA_DIR/app.log" || { echo "::error::WKWebView did not finish loading pklab.html"; exit 1; }
echo "::notice::WKWebView finished loading pklab.html from PKLab on 8732"
if [ "$#" -gt 0 ]; then
  grep '^PKLab: Retina ' "$PKLAB_TEST_DATA_DIR/app.log" | one_notice
fi
check_game() {
  for attempt in {1..30}; do
    grep -Fq 'PKLab: presented two distinct nonuniform game frames' "$PKLAB_TEST_DATA_DIR/app.log" && break
    sleep 1
  done
  if ! grep -Fq 'PKLab: presented two distinct nonuniform game frames' "$PKLAB_TEST_DATA_DIR/app.log"; then
    grep '^PKLab: probe ' "$PKLAB_TEST_DATA_DIR/app.log" | tail -8 | sed 's/^/::notice::/' || true
    echo "::error::No changing image in the child window"
    exit 1
  fi
  echo "::notice::The Cocoa game surface presented two different nonuniform frames from Palette.nds"
  for attempt in {1..45}; do
    grep -q '^PKLab: geometry answered ' "$PKLAB_TEST_DATA_DIR/app.log" && break
    sleep 1
  done
  grep '^PKLab: geometry ' "$PKLAB_TEST_DATA_DIR/app.log" | one_notice || true
  status=0
  for phase in initial resized hidden visible minimized restored asking answered; do
    grep -q "^PKLab: geometry $phase .* ok=true$" "$PKLAB_TEST_DATA_DIR/app.log" || { echo "::error::Window check failed: $phase"; status=1; }
  done
  sleep 1
  grep -E '^PKLab: (key|click) ' "$PKLAB_TEST_DATA_DIR/app.log" | sort | uniq -c | one_notice || true
  for sign in 'key 88 down=true' 'key 88 down=false' 'click Pressed' 'click Released'; do
    test "$(grep -c "^PKLab: $sign" "$PKLAB_TEST_DATA_DIR/app.log")" -ge 2 || { echo "::error::The game did not receive twice: $sign"; status=1; }
  done
}
check_game
window="$(swift ci/mac-window.swift "$pid")" || window=""
if [[ "$window" =~ ^[0-9]+$ ]] && screencapture -x -o -l "$window" "$PKLAB_TEST_DATA_DIR/window.png"; then
  mv "$PKLAB_TEST_DATA_DIR/window.png" target/mac-window.png
else
  echo "::warning::Window capture unavailable on this runner"
fi
kill -0 "$pid"
curl -fs --max-time 5 "$url" -o "$PKLAB_TEST_DATA_DIR/again"
grep -iq '<!doctype html>' "$PKLAB_TEST_DATA_DIR/again"
echo "::notice::PKLab $as on a $machine Mac served HTML on port 8732, WKWebView loaded it and the process remained alive"
if [ "$#" -eq 0 ]; then
  post() {
    curl -fsS --max-time 60 -H 'Content-Type: application/json' --data "$2" "http://localhost:8732/api/$1" | python3 -c 'import json,sys; sys.exit(0 if json.load(sys.stdin).get("ok") else 1)'
  }
  post stop '{}'
  rom="$PKLAB_TEST_DATA_DIR/roms/Battery.gbc"
  python3 - "$rom" <<'PY'
import pathlib, sys
rom = bytearray(32768)
rom[256:260] = bytes.fromhex("00 c3 50 01")
rom[336:348] = bytes.fromhex("3e 0a ea 00 00 3e 42 ea 00 a0 18 fe")
rom[327], rom[329] = 3, 2
rom[333] = (-sum(rom[308:333]) - 25) & 255
pathlib.Path(sys.argv[1]).write_bytes(rom)
PY
  post launch "$(python3 -c 'import json,sys; print(json.dumps({"engine":"mgba","rom":sys.argv[1]}))' "$rom")"
  sleep 1
  lsof -nP -a -p "$pid" -iTCP:8732 -sTCP:LISTEN
  quit_app() {
    osascript - "$pid" <<'APPLESCRIPT'
use framework "AppKit"
on run argv
  set targetApp to current application's NSRunningApplication's runningApplicationWithProcessIdentifier:((item 1 of argv) as integer)
  if not (targetApp's terminate() as boolean) then error "Quit refused"
end run
APPLESCRIPT
  }
  echo cancel >"$PKLAB_TEST_DATA_DIR/quit-answer"
  quit_app
  for attempt in {1..10}; do
    grep -Fq 'PKLab: asked before leaving the game, cancel' "$PKLAB_TEST_DATA_DIR/app.log" && break
    sleep 1
  done
  grep -Fq 'PKLab: asked before leaving the game, cancel' "$PKLAB_TEST_DATA_DIR/app.log" || { echo "::error::Quitting during a game did not ask"; exit 1; }
  sleep 2
  kill -0 "$pid" 2>/dev/null || { echo "::error::Cancelling did not keep PKLab open"; exit 1; }
  curl -fs --max-time 5 "$url" -o /dev/null
  echo "::notice::Quit during a game asked first; Cancel kept PKLab running"
  echo no >"$PKLAB_TEST_DATA_DIR/quit-answer"
  quit_app
  for attempt in {1..20}; do
    kill -0 "$pid" 2>/dev/null || break
    sleep 1
  done
  if kill -0 "$pid" 2>/dev/null; then echo "::error::Quit timed out"; exit 1; fi
  trap - EXIT
  grep -q 'PKLab: game stopped before exit' "$PKLAB_TEST_DATA_DIR/app.log" || { echo "::error::No shutdown acknowledgement"; exit 1; }
  python3 -c 'import pathlib,sys; sys.exit(0 if pathlib.Path(sys.argv[1]).read_bytes()[:1] == b"B" else 1)' "${rom%.gbc}.sav"
  echo "::notice::Quit by PID stopped the game before exit; Battery.sav starts with 0x42 after exit"
fi
exit "$status"
