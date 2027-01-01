#!/bin/bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SRC="${SRC:-$ROOT}"
TARGET="${CARGO_TARGET_DIR:-$ROOT/rust/target}"
WORK="${WORK:-$HOME/pkbuild}"
OUT="${OUT:-$WORK/PKLab-x86_64.AppImage}"
TOOLS="${TOOL_CACHE:-$WORK/dl}"
LIB=/usr/lib/x86_64-linux-gnu
WEBKIT="$LIB/webkit2gtk-4.1"
SCANNER="$LIB/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner"
TOOL_URL="https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
TOOL_SHA="e8c1169c4af66c3184d7ee110713d4be04befe671fa358e2c1591ee840553b03"
RUNTIME_URL="https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64"
RUNTIME_SHA="617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46"
SOUND="alsa app audioconvert audioresample autodetect coreelements interleave playback pulseaudio typefindfunctions volume"
HOST="ld-linux-x86-64 libanl libc libdl libm libmvec libpthread libresolv librt libutil
libstdc++ libgcc_s libGL libEGL libGLdispatch libGLX libOpenGL libdrm libglapi libgbm
libxcb libX11 libX11-xcb libxcb-dri2 libxcb-dri3 libwayland-client libwayland-server
libasound libfontconfig libfreetype libharfbuzz libcom_err libexpat libgpg-error libICE libSM
libusb-1.0 libuuid libz libjack libpipewire-0.3 libfribidi libgmp libudev"

fail() {
  printf '%s\n' "$1" >&2
  exit 1
}

fetch() {
  [ -f "$TOOLS/$1" ] || curl -fsSL -o "$TOOLS/$1" "$2"
  echo "$3  $TOOLS/$1" | sha256sum -c - || fail "$1 : empreinte inattendue"
}

[ "$(uname -m)" = x86_64 ] || fail "Linux x86_64 seulement"
for tool in cargo patchelf curl python3 glib-compile-schemas gdk-pixbuf-query-loaders; do
  PATH="$PATH:$LIB/glib-2.0:$LIB/gdk-pixbuf-2.0" command -v "$tool" >/dev/null || fail "$tool manque"
done

for name in pklab.html favicon.png mgba_gen2_bridge.lua mgba_gen3_bridge.lua data/fonds data/ui/held_items.png boxart; do
  [ -e "$SRC/$name" ] || fail "ressource absente : $name"
done

mkdir -p "$TOOLS" "$(dirname "$OUT")"
fetch appimagetool "$TOOL_URL" "$TOOL_SHA"
fetch runtime-x86_64 "$RUNTIME_URL" "$RUNTIME_SHA"
chmod +x "$TOOLS/appimagetool"

(cd "$ROOT/rust" && cargo build --release --locked -j "${JOBS:-4}" -p pklab-app)
(cd "$ROOT/rust" && cargo build --release --locked -j "${JOBS:-4}" -p pklab-update --bin pklab-livraison)

APP=$(mktemp -d "$WORK/AppDir.XXXXXX")
trap 'rm -rf -- "$APP"' EXIT
chmod 755 "$APP"
INNER="$APP$WEBKIT"
mkdir -p "$APP/usr/bin" "$APP/usr/share/pklab" "$INNER/injected-bundle" \
  "$APP/usr/lib/gstreamer-1.0" "$APP/usr/lib/gio" "$APP/usr/lib/loaders" "$APP/usr/share/schemas" \
  "$APP/usr/share/mime" "$APP/usr/share/icons/Adwaita" "$APP/usr/share/icons/hicolor"

"$TARGET/release/pklab-livraison" ressources "$SRC" "$APP/usr/share/pklab"
[ -z "${PKLAB_SOCIAL_ENDPOINT_FILE:-}" ] ||
  cp "$PKLAB_SOCIAL_ENDPOINT_FILE" "$APP/usr/share/pklab/social_endpoint.txt"
cp "$TARGET/release/PKLab" "$APP/usr/bin/PKLab"
cp "$WEBKIT/WebKitWebProcess" "$WEBKIT/WebKitNetworkProcess" "$WEBKIT/WebKitGPUProcess" "$INNER/"
cp "$WEBKIT/injected-bundle/libwebkit2gtkinjectedbundle.so" "$INNER/injected-bundle/"
cp "$SCANNER" "$APP/usr/bin/"
for name in $SOUND; do
  cp "$LIB/gstreamer-1.0/libgst$name.so" "$APP/usr/lib/gstreamer-1.0/"
done
cp "$LIB"/gdk-pixbuf-2.0/2.10.0/loaders/libpixbufloader-svg.so "$APP/usr/lib/loaders/"
"$LIB/gdk-pixbuf-2.0/gdk-pixbuf-query-loaders" "$APP/usr/lib/loaders/libpixbufloader-svg.so" |
  sed "s|\"$APP/|\"|" >"$APP/usr/lib/loaders/loaders.cache"
cp /usr/share/glib-2.0/schemas/org.gtk.Settings.*.xml "$APP/usr/share/schemas/"
glib-compile-schemas "$APP/usr/share/schemas"
rm "$APP"/usr/share/schemas/*.xml
cp /usr/share/mime/mime.cache "$APP/usr/share/mime/"
cp -r /usr/share/icons/Adwaita/index.theme /usr/share/icons/Adwaita/scalable "$APP/usr/share/icons/Adwaita/"
cp /usr/share/icons/hicolor/index.theme "$APP/usr/share/icons/hicolor/"

skipped() {
  local base="${1%%.so*}"
  case " $(echo $HOST) " in *" $base "*) return 0 ;; esac
  return 1
}

linked() {
  find "$APP/usr" -type f \( -name '*.so*' -o -perm -u+x \) -print0 | { xargs -0 ldd 2>/dev/null || true; }
}

linked |
  awk '$2 == "=>" && $3 ~ /^\// {print $1, $3}' | sort -u |
  while read -r name path; do
    skipped "$name" || cp -L "$path" "$APP/usr/lib/$name"
  done

python3 - "$APP/usr/lib/libwebkit2gtk-4.1.so.0" "$WEBKIT" <<'EOF'
import sys
path, old = sys.argv[1], sys.argv[2].encode()
data = open(path, "rb").read()
if not data.count(old):
    sys.exit("chemin de WebKit introuvable")
open(path, "wb").write(data.replace(old, b"usr//" + old[len(b"/usr/"):]))
EOF

find "$APP/usr" -type f \( -name '*.so*' -o -perm -u+x \) -print0 |
  while IFS= read -r -d '' file; do
    head -c 4 "$file" | grep -q ELF || continue
    strip --strip-unneeded "$file"
    from=$(realpath --relative-to="$(dirname "$file")" "$APP/usr/lib")
    patchelf --set-rpath "\$ORIGIN/$from" "$file"
  done

missing=$(linked | grep 'not found' | sort -u || true)
[ -z "$missing" ] || fail "bibliothèques introuvables : $missing"

cat >"$APP/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export PKLAB_RES_DIR="$HERE/usr/share/pklab"
export GDK_PIXBUF_MODULE_FILE="$HERE/usr/lib/loaders/loaders.cache"
export GIO_MODULE_DIR="$HERE/usr/lib/gio"
export GSETTINGS_SCHEMA_DIR="$HERE/usr/share/schemas"
export GST_PLUGIN_SCANNER="$HERE/usr/bin/gst-plugin-scanner"
export GST_PLUGIN_SYSTEM_PATH_1_0="$HERE/usr/lib/gstreamer-1.0"
export XDG_DATA_DIRS="${XDG_DATA_DIRS:-/usr/local/share:/usr/share}:$HERE/usr/share"
export WEBKIT_DISABLE_DMABUF_RENDERER="${WEBKIT_DISABLE_DMABUF_RENDERER-1}"
cd "$HERE" || exit 1
exec "$HERE/usr/bin/PKLab" "$@"
EOF
chmod 755 "$APP/AppRun"
cat >"$APP/pklab.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=PKLab
Comment=Pokémon companion with built-in emulators
Exec=PKLab
Icon=pklab
Categories=Game;
Terminal=false
StartupWMClass=PKLab
EOF
cp "$SRC/app/assets/pklab_256.png" "$APP/pklab.png"
ln -s pklab.png "$APP/.DirIcon"

STAGED="$OUT.partiel"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$TOOLS/appimagetool" --no-appstream \
  --runtime-file "$TOOLS/runtime-x86_64" "$APP" "$STAGED"
chmod 755 "$STAGED"
mv -f -- "$STAGED" "$OUT"
[ -z "${LIST:-}" ] || (cd "$APP" && find . -type f -not -path './usr/share/pklab/*' -printf '%s %P\n' | sort -rn) >"$LIST"
du -sh "$APP" "$OUT"
sha256sum "$OUT"