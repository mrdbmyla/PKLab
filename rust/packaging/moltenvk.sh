#!/bin/bash
set -euo pipefail

VERSION=1.4.2
SHA256=f95765a6229cb7b915990a2890ce12ebe36a730b021545d3d52ae69ce4c4024e
URL="https://github.com/KhronosGroup/MoltenVK/releases/download/v$VERSION/MoltenVK-macos.tar"
RUST="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$RUST/target}"

fail() {
  printf '%s\n' "$1" >&2
  exit 1
}

STAGE=$(mktemp -d "${TMPDIR:-/tmp}/moltenvk.XXXXXX")
trap 'rm -rf -- "$STAGE"' EXIT

install_library() {
  local app="$1" archive="$STAGE/MoltenVK-macos.tar" found
  local library="$app/Contents/Frameworks/libMoltenVK.dylib"
  local licences="$app/Contents/Resources/licences"
  [ -d "$app/Contents/MacOS" ] || fail "paquet absent : $app"
  if [ -n "${MOLTENVK_ARCHIVE:-}" ]; then
    cp "$MOLTENVK_ARCHIVE" "$archive"
  else
    curl -fsSL --retry 3 --proto '=https' --proto-redir '=https' -o "$archive" "$URL"
  fi
  found=$(shasum -a 256 "$archive" | awk '{ print $1 }')
  [ "$found" = "$SHA256" ] || fail "MoltenVK $VERSION : empreinte $found au lieu de $SHA256"
  mkdir "$STAGE/archive"
  tar -xf "$archive" -C "$STAGE/archive" \
    MoltenVK/LICENSE MoltenVK/MoltenVK/dynamic/dylib/macOS/libMoltenVK.dylib
  mkdir -p "$app/Contents/Frameworks" "$licences"
  cp "$STAGE/archive/MoltenVK/MoltenVK/dynamic/dylib/macOS/libMoltenVK.dylib" "$library"
  [ "$(lipo -archs "$library" | wc -w | tr -d ' ')" = 2 ] && lipo "$library" -verify_arch arm64 x86_64 ||
    fail "libMoltenVK.dylib : arm64 et x86_64 attendus"
  chmod 755 "$library"
  cp "$STAGE/archive/MoltenVK/LICENSE" "$licences/MoltenVK-LICENSE.txt"
  cp "$RUST/packaging/moltenvk_tiers.txt" "$licences/MoltenVK-TIERS.txt"
  codesign --force --sign - --timestamp=none "$library"
  codesign --verify --strict "$library"
  printf 'MoltenVK %s universelle : %s octets\n' "$VERSION" "$(wc -c <"$library" | tr -d ' ')"
}

test_program() {
  local messages="$STAGE/messages.json" program
  cargo test "$@" --no-run --message-format=json >"$messages"
  program=$(grep -o '"executable":"[^"]*"' "$messages" | tail -1 | cut -d'"' -f4)
  [ -x "$program" ] || fail "programme d'essai introuvable"
  printf '%s\n' "$program"
}

explain_crash() {
  local report=""
  for _ in $(seq 15); do
    report=$(ls -t "$HOME/Library/Logs/DiagnosticReports/"PKLab*.ips 2>/dev/null | head -1 || true)
    [ -z "$report" ] || break
    sleep 2
  done
  [ -n "$report" ] || return 0
  python3 - "$report" <<'PY' || true
import json, sys
text = open(sys.argv[1], errors="replace").read().split("\n", 1)[1]
report = json.loads(text)
print("ARRET :", report.get("termination"), report.get("asi"))
images = report.get("usedImages", [])
for frame in report["threads"][report.get("faultingThread", 0)]["frames"][:25]:
    print("ARRET :", images[frame["imageIndex"]].get("name"), frame.get("symbol"))
PY
}

prove() {
  local package="$1" app="$1" essai="$STAGE/essai.app/Contents" program copied="" verdict status=0
  case "$package" in *.zip)
    mkdir "$STAGE/paquet"
    ditto -x -k "$package" "$STAGE/paquet"
    app="$STAGE/paquet/PKLab.app"
    ;;
  esac
  [ -f "$app/Contents/Frameworks/libMoltenVK.dylib" ] || fail "libMoltenVK.dylib absente du paquet"
  codesign --verify --deep --strict "$app"
  mkdir -p "$essai/MacOS" "$essai/Frameworks"
  cp "$app/Contents/Frameworks/libMoltenVK.dylib" "$essai/Frameworks/"

  cd "$RUST"
  if [ ! -e vendor/zakuro/Cargo.lock ]; then
    cp Cargo.lock vendor/zakuro/Cargo.lock
    copied=1
  fi
  program=$(test_program --manifest-path vendor/zakuro/Cargo.toml -p zakuro-gpu --features vulkan --release --lib) || status=$?
  [ -z "$copied" ] || rm -f vendor/zakuro/Cargo.lock
  [ "$status" = 0 ] || exit "$status"
  cp "$program" "$essai/MacOS/rendu"
  program=$(test_program --locked -p pklab-emu --test ctr)
  cp "$program" "$essai/MacOS/console"

  "$app/Contents/MacOS/PKLab" --essai-carte-graphique || status=$?
  if [ "$status" = 0 ]; then
    "$essai/MacOS/rendu" --exact raster::tests::what_draws_on_this_computer --nocapture 2>&1 |
      tee "$STAGE/rendu.txt" || status=$?
    verdict=$(grep '^RENDU : ' "$STAGE/rendu.txt" || true)
  else
    verdict="RENDU : repli logiciel, le pilote Vulkan s'arrete au demarrage (code $status)"
    explain_crash
    [ -n "${PKLAB_EXIGE_PILOTE:-}" ] || status=0
  fi
  [ -n "$verdict" ] || fail "aucun verdict de rendu"
  [ -z "${GITHUB_STEP_SUMMARY:-}" ] || printf '%s\n' "$verdict" >>"$GITHUB_STEP_SUMMARY"
  [ "$status" = 0 ] || exit "$status"
  PKLAB_ESSAI_CARTE="$app/Contents/MacOS/PKLab" "$essai/MacOS/console" --exact a_computer_without_vulkan_draws_in_software_and_says_so --nocapture
  if [ "${2:-}" = tout ]; then
    "$essai/MacOS/rendu"
  fi
  printf '%s\n' "$verdict"
}

case "${1:-}" in
  installer) install_library "${2:?chemin de PKLab.app}" ;;
  prouver) prove "${2:?chemin de PKLab.app ou du zip}" "${3:-}" ;;
  *) fail "usage : moltenvk.sh installer <PKLab.app> | prouver <PKLab.app ou zip> [tout]" ;;
esac
