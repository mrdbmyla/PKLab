set -euo pipefail
test "$(uname -m)" = arm64
export PKLAB_PORT=8732 PKLAB_SILENT=1
export PKLAB_TEST_DATA_DIR="$(mktemp -d)"
if [ "$#" -eq 0 ]; then
  export PKLAB_RES_DIR="$GITHUB_WORKSPACE"
  export PKLAB_FRAME_PROBE=1
  rustc --edition 2021 ci/palette.rs -o target/palette
  target/palette
else
  unset PKLAB_RES_DIR
fi
export PKLAB_SOCIAL_CONFIG="$PKLAB_TEST_DATA_DIR/profile.json"
url=http://localhost:8732/pklab.html
if lsof -nP -iTCP:8732 -sTCP:LISTEN; then
  echo "::error::Test port is occupied"
  exit 1
fi
"${1:-target/debug/PKLab}" >"$PKLAB_TEST_DATA_DIR/app.log" 2>&1 &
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
if [ "$#" -eq 0 ]; then
  rom="$PKLAB_TEST_DATA_DIR/roms/Palette.nds"
  cp target/Palette.nds "$rom"
  body="$(python3 -c 'import json,sys; print(json.dumps({"engine":"melonds","rom":sys.argv[1]}))' "$rom")"
  curl -fsS --max-time 60 -H 'Content-Type: application/json' --data "$body" http://localhost:8732/api/launch | python3 -c 'import json,sys; sys.exit(0 if json.load(sys.stdin).get("ok") else 1)' || { echo "::error::Handmade DS cartridge failed to launch"; exit 1; }
  for attempt in {1..30}; do
    grep -Fq 'PKLab: presented two distinct nonuniform game frames' "$PKLAB_TEST_DATA_DIR/app.log" && break
    sleep 1
  done
  grep -Fq 'PKLab: presented two distinct nonuniform game frames' "$PKLAB_TEST_DATA_DIR/app.log" || { echo "::error::No changing image in the child window"; exit 1; }
  echo "::notice::The Cocoa game surface presented two different nonuniform frames from Palette.nds"
fi
window="$(swift ci/mac-window.swift "$pid")" || window=""
if [[ "$window" =~ ^[0-9]+$ ]] && screencapture -x -o -l "$window" "$PKLAB_TEST_DATA_DIR/window.png"; then
  mv "$PKLAB_TEST_DATA_DIR/window.png" target/mac-window.png
else
  echo "::warning::Window capture unavailable on this runner"
fi
kill -0 "$pid"
curl -fs --max-time 5 "$url" -o "$PKLAB_TEST_DATA_DIR/again"
grep -iq '<!doctype html>' "$PKLAB_TEST_DATA_DIR/again"
echo "::notice::PKLab arm64 served HTML on port 8732, WKWebView loaded it and the process remained alive"
