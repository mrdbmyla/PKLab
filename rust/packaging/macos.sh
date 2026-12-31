#!/bin/bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SRC="${SRC:-$ROOT}"
TARGET="${CARGO_TARGET_DIR:-$ROOT/rust/target}"
WORK="${WORK:-$HOME/pkbuild}"
NAME=PKLab-macos-arm64.zip
BUNDLE_ID=io.github.mrdbmyla.pklab
export MACOSX_DEPLOYMENT_TARGET=13.3

fail() {
  printf '%s\n' "$1" >&2
  exit 1
}

[ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] || fail "macOS arm64 seulement"
for tool in cargo sips iconutil codesign ditto plutil lipo otool shasum; do
  command -v "$tool" >/dev/null || fail "$tool manque"
done

VERSION=$(awk -F'"' '/^\[/ { section = $0 }
  section == "[package]" && /^version[[:space:]]*=/ { print $2; exit }' "$ROOT/rust/crates/pklab-app/Cargo.toml")
printf '%s' "$VERSION" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || fail "version illisible dans pklab-app/Cargo.toml"

ICON="$SRC/app/assets/pklab_256.png"
for name in pklab.html favicon.png mgba_gen2_bridge.lua mgba_gen3_bridge.lua app/assets/pklab_256.png; do
  [ -f "$SRC/$name" ] || fail "ressource absente : $name"
done

missing=""
while read -r folder least; do
  count=0
  [ ! -d "$SRC/$folder" ] || count=$(find "$SRC/$folder" -type f ! -name .DS_Store | wc -l | tr -d ' ')
  [ "$count" -ge "$least" ] || missing="$missing
  $folder : $count fichiers sur $least au moins"
done <<'EOF'
boxart 25
data/fonds 25
data/sprites 1614
data/hd 1614
data/snaps 25
data/ui 460
data/fiche 14
data/fonts 4
data/tuto 2
EOF
[ -z "${CI:-}" ] || missing="$missing
  images privees : jamais empaquetees en CI"
LABEL=""
if [ -n "$missing" ]; then
  printf 'RESSOURCES ABSENTES (non suivies par Git) :%s\n' "$missing" >&2
  [ "${PKLAB_PAQUET_INCOMPLET:-}" = 1 ] ||
    fail "paquet refuse ; PKLAB_PAQUET_INCOMPLET=1 pour un essai non publiable"
  NAME=PKLab-macos-arm64-INCOMPLET.zip
  LABEL='
  <key>CFBundleDisplayName</key>
  <string>PKLab (essai incomplet)</string>'
fi
OUT="${OUT:-$WORK/$NAME}"
[ -z "$missing" ] || [ "$(basename "$OUT")" != PKLab-macos-arm64.zip ] ||
  fail "un paquet incomplet ne peut pas porter le nom de l'asset de mise a jour"

(cd "$ROOT/rust" && cargo build --release --locked -j "${JOBS:-4}" -p pklab-app)
(cd "$ROOT/rust" && cargo build --release --locked -j "${JOBS:-4}" -p pklab-update --bin pklab-livraison)

mkdir -p "$WORK" "$(dirname "$OUT")"
STAGE=$(mktemp -d "$WORK/paquet.XXXXXX")
trap 'rm -rf -- "$STAGE"' EXIT
APP="$STAGE/PKLab.app"
RES="$APP/Contents/Resources"
mkdir -p "$APP/Contents/MacOS" "$RES"

"$TARGET/release/pklab-livraison" ressources "$SRC" "$RES"
[ -z "${PKLAB_SOCIAL_ENDPOINT_FILE:-}" ] ||
  cp "$PKLAB_SOCIAL_ENDPOINT_FILE" "$RES/social_endpoint.txt"
if [ -n "$missing" ]; then
  rm -rf -- "$RES/boxart" "$RES/data/fonds" "$RES/data/hd" "$RES/data/snaps" "$RES/data/sprites"
  [ ! -d "$RES/data/ui" ] || find "$RES/data/ui" -mindepth 1 -maxdepth 1 ! -name balls -exec rm -rf -- {} +
  printf 'Paquet d essai sans les images privees.%s\n' "$missing" >"$RES/PAQUET_INCOMPLET.txt"
fi
[ -z "$(cd "$RES" && LC_ALL=C find . -name '*[! -~]*')" ] ||
  fail "nom de ressource non ASCII : la mise a jour le refuserait"

BIN="$APP/Contents/MacOS/PKLab"
cp "$TARGET/release/PKLab" "$BIN"
chmod 755 "$BIN"
[ "$(lipo -archs "$BIN")" = arm64 ] || fail "programme non arm64"
foreign=$(otool -L "$BIN" | tail -n +2 | awk '{ print $1 }' | grep -Ev '^(/usr/lib/|/System/)' || true)
[ -z "$foreign" ] || fail "bibliotheques hors systeme : $foreign"

ICONS="$STAGE/PKLab.iconset"
mkdir "$ICONS"
for size in 16 32 128 256; do
  sips -z "$size" "$size" "$ICON" --out "$ICONS/icon_${size}x${size}.png" >/dev/null
done
for size in 16 32 128; do
  double=$((size * 2))
  sips -z "$double" "$double" "$ICON" --out "$ICONS/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONS" -o "$RES/PKLab.icns"

cat >"$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>fr</string>$LABEL
  <key>CFBundleExecutable</key>
  <string>PKLab</string>
  <key>CFBundleIconFile</key>
  <string>PKLab</string>
  <key>CFBundleIdentifier</key>
  <string>$BUNDLE_ID</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>PKLab</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>$VERSION</string>
  <key>CFBundleVersion</key>
  <string>$VERSION</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.games</string>
  <key>LSMinimumSystemVersion</key>
  <string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSLocalNetworkUsageDescription</key>
  <string>PKLab se connecte aux PC de tes amis sur le réseau local pour la coop et les échanges.</string>
  <key>NSAppTransportSecurity</key>
  <dict>
    <key>NSAllowsLocalNetworking</key>
    <true/>
  </dict>
</dict>
</plist>
EOF
plutil -lint "$APP/Contents/Info.plist"

bash "$ROOT/rust/packaging/moltenvk.sh" installer "$APP"
codesign --force --sign - --timestamp=none "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"

STAGED="$STAGE/$NAME"
ditto -c -k --keepParent --norsrc --noextattr --noqtn "$APP" "$STAGED"
mkdir "$STAGE/relu"
ditto -x -k "$STAGED" "$STAGE/relu"
codesign --verify --deep --strict "$STAGE/relu/PKLab.app"
"$TARGET/release/pklab-livraison" mac "$STAGED" "$VERSION"

mv -f -- "$STAGED" "$OUT"
du -sh "$APP" "$OUT"
shasum -a 256 "$OUT"
