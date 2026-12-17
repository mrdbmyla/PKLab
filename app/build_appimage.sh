#!/bin/bash
set -euo pipefail
SRC="${SRC:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
EMU="${EMU:-/root/pklab}"
WORK="${WORK:-$HOME/pkbuild}"
OUT="${OUT:-$WORK/PKLab-x86_64.AppImage}"
RUNTIME_APPDIR="${RUNTIME_APPDIR:-}"
TOOL_CACHE="${TOOL_CACHE:-$WORK/dl}"
PY_URL="https://github.com/astral-sh/python-build-standalone/releases/download/20261110/cpython-3.12.16%2B20261110-x86_64-unknown-linux-gnu-install_only.tar.gz"
PY_SHA="c2f87d4b4e8db3abddb0f116c6ccfc503d0cbdbb9ee8faacddad1b679ec12e99"
TOOL_URL="https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
RUNTIME_URL="https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64"
TOOL_SHA="e8c1169c4af66c3184d7ee110713d4be04befe671fa358e2c1591ee840553b03"
RUNTIME_SHA="617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46"
DEBS="libnss3 libnspr4 libxcb-cursor0 libxkbfile1"
APP_PIP="cryptography==50.0.0 websockets==17.0.1 pillow==13.0.0"
PIP="$APP_PIP numpy==2.5.5 pywebview==6.2.1 bottle==0.13.4 proxy_tools==0.1.0 qtpy==2.4.3 PyQt6==6.12.1 PyQt6-Qt6==6.12.0 PyQt6-sip==13.13.1 PyQt6-WebEngine==6.140.1 PyQt6-WebEngine-Qt6==6.140.0"
KEEP_PYQT="QtCore QtGui QtWidgets QtNetwork QtWebChannel QtWebEngineCore QtWebEngineWidgets QtPrintSupport QtOpenGL QtOpenGLWidgets QtDBus QtPositioning QtQml QtQuick QtQuickWidgets"
LOCALES="en-US fr es de it"

if [ "$(uname -m)" != x86_64 ]; then
  printf '%s\n' 'This build targets Linux x86_64.' >&2
  exit 1
fi

mkdir -p "$WORK" "$(dirname "$OUT")"
APPDIR=$(mktemp -d "$WORK/AppDir.XXXXXX")
STAGING=$(mktemp -d "$(dirname "$OUT")/.pklab-appimage.XXXXXX")
trap 'rm -rf -- "$APPDIR" "$STAGING"' EXIT
DL="$WORK/dl"
mkdir -p "$APPDIR/usr/share/pklab"

if [ -z "$RUNTIME_APPDIR" ]; then
  mkdir -p "$DL" "$TOOL_CACHE"
  [ -f "$DL/python.tar.gz" ] || curl -fsSL -o "$DL/python.tar.gz" "$PY_URL"
  echo "$PY_SHA  $DL/python.tar.gz" | sha256sum -c -
  [ -x "$TOOL_CACHE/appimagetool" ] || { curl -fsSL -o "$TOOL_CACHE/appimagetool" "$TOOL_URL"; chmod +x "$TOOL_CACHE/appimagetool"; }
  [ -f "$TOOL_CACHE/runtime-x86_64" ] || curl -fsSL -o "$TOOL_CACHE/runtime-x86_64" "$RUNTIME_URL"
elif [ ! -x "$RUNTIME_APPDIR/usr/py/bin/python3" ] || [ ! -x "$TOOL_CACHE/appimagetool" ] || [ ! -f "$TOOL_CACHE/runtime-x86_64" ]; then
  printf '%s\n' 'Offline build requires a prepared AppDir and a cached appimagetool and runtime.' >&2
  exit 1
fi
echo "$TOOL_SHA  $TOOL_CACHE/appimagetool" | sha256sum -c -
echo "$RUNTIME_SHA  $TOOL_CACHE/runtime-x86_64" | sha256sum -c -

if [ -n "$RUNTIME_APPDIR" ]; then
  cp -a "$RUNTIME_APPDIR/usr/py" "$APPDIR/usr/"
  "$APPDIR/usr/py/bin/python3" -c "import cryptography, websockets, PIL" 2>/dev/null ||
    "$APPDIR/usr/py/bin/python3" -m pip install --no-cache-dir --no-warn-script-location --root-user-action=ignore -q $APP_PIP
else
  tar -xzf "$DL/python.tar.gz" -C "$APPDIR/usr"
  mv "$APPDIR/usr/python" "$APPDIR/usr/py"
  PY="$APPDIR/usr/py/bin/python3"
  "$PY" -m pip install --no-cache-dir --no-warn-script-location --root-user-action=ignore -q $PIP
  SITE="$APPDIR/usr/py/lib/python3.12/site-packages"
  Q="$SITE/PyQt6/Qt6"

  rm -rf "$DL/debs" && mkdir -p "$DL/debs"
  (cd "$DL/debs" && apt-get download $DEBS >/dev/null 2>&1)
  for d in "$DL"/debs/*.deb; do dpkg-deb -x "$d" "$DL/debs/x"; done
  cp -L "$DL"/debs/x/usr/lib/x86_64-linux-gnu/*.so* "$Q/lib/"
  [ -d "$DL/debs/x/usr/lib/x86_64-linux-gnu/nss" ] && cp -L "$DL"/debs/x/usr/lib/x86_64-linux-gnu/nss/*.so* "$Q/lib/"
  command -v patchelf >/dev/null || { printf "%s\n" "patchelf is required for a fresh build." >&2; exit 1; }
  for f in "$DL"/debs/x/usr/lib/x86_64-linux-gnu/*.so* "$DL"/debs/x/usr/lib/x86_64-linux-gnu/nss/*.so*; do
    [ -e "$f" ] && patchelf --set-rpath '$ORIGIN' "$Q/lib/$(basename "$f")"
  done

  for m in "$SITE"/PyQt6/Qt*.abi3.so; do
    n=$(basename "$m" .abi3.so)
    case " $KEEP_PYQT " in *" $n "*) ;; *) rm -f "$m" "$SITE/PyQt6/$n.pyi";; esac
  done
  rm -rf "$Q/qml" "$Q/plugins/sqldrivers" "$Q/plugins/multimedia" "$Q/plugins/qmltooling" "$Q/plugins/sensors" \
    "$Q/plugins/texttospeech" "$Q/plugins/designer" "$Q/plugins/canbus" "$Q/plugins/renderers" "$Q/plugins/assetimporters" \
    "$Q/plugins/position" "$Q/plugins/geometryloaders" "$Q/plugins/sceneparsers" "$Q/plugins/printsupport" \
    "$Q/plugins/platformthemes/libqgtk3.so" "$Q/plugins/wayland"* "$Q/plugins/egldeviceintegrations"
  find "$Q/plugins/platforms" -type f ! -name "libqxcb.so" ! -name "libqoffscreen.so" -delete
  find "$Q/translations" -maxdepth 1 -name "*.qm" -delete
  for f in "$Q"/translations/qtwebengine_locales/*.pak; do
    b=$(basename "$f" .pak)
    case " $LOCALES " in *" $b "*) ;; *) rm -f "$f";; esac
  done

  needed=$(mktemp)
  roots=$(ls "$SITE"/PyQt6/*.so; find "$Q/plugins" -name "*.so"; echo "$Q/libexec/QtWebEngineProcess"; ls "$Q"/lib/libnss*.so* "$Q"/lib/libsoftokn3.so* "$Q"/lib/libfreebl*.so* "$Q"/lib/libsmime3.so* 2>/dev/null || true)
  for f in $roots; do
    LD_LIBRARY_PATH="$Q/lib" ldd "$f" 2>/dev/null | awk '{print $3}' | grep "^$Q/lib/" || true
    basename "$f"
  done | xargs -n1 basename | sort -u > "$needed"
  for f in "$Q"/lib/lib*.so*; do
    b=$(basename "$f")
    grep -qx "$b" "$needed" && continue
    case "$b" in libnss*|libnspr*|libplc*|libplds*|libsmime*|libsoftokn*|libfreebl*|libnssckbi*|libnssdbm*) continue;; esac
    rm -f "$f"
  done
  rm -f "$needed"
  find "$APPDIR/usr/py" -depth -type d \( -name "test" -o -name "tests" -o -name "idlelib" -o -name "tkinter" -o -name "turtledemo" -o -name "ensurepip" \) -exec rm -rf {} +
  find "$APPDIR/usr/py" -name "*.so*" -type f -exec strip --strip-unneeded {} + 2>/dev/null || true
  rm -rf "$APPDIR/usr/py/lib/python3.12/lib-dynload/_tkinter"* "$APPDIR/usr/py/lib/libtcl"* "$APPDIR/usr/py/lib/libtk"* "$APPDIR/usr/py/lib/tcl"* "$APPDIR/usr/py/lib/tk"* "$APPDIR/usr/py/share"
fi

R="$APPDIR/usr/share/pklab"
mkdir -p "$R/app/assets"
for f in "$SRC"/app/*.py; do
  case "$(basename "$f")" in build_*|make_update.py) ;; *) cp "$f" "$R/app/";; esac
done
cp "$SRC/app/assets/pklab_256.png" "$R/app/assets/"
cp "$SRC/pklab.html" "$SRC/mgba_gen3_bridge.lua" "$SRC/mgba_gen2_bridge.lua" "$SRC/favicon.png" "$R/"
if [ -n "${PKLAB_SOCIAL_ENDPOINT_FILE:-}" ]; then
  cp "$PKLAB_SOCIAL_ENDPOINT_FILE" "$R/social_endpoint.txt"
fi
for top in data boxart; do
  (cd "$SRC" && find "$top" -type f ! -name "*.bak*" ! -name "*.tsv" ! -path "*avant*" -print0) | (cd "$SRC" && xargs -0 cp --parents -t "$R")
done
mkdir -p "$R/emulators/mgba" "$R/emulators/melonds"
cp "$EMU/mgba/mGBA.AppImage" "$R/emulators/mgba/"
cp "$EMU/melonds/melonDS.AppImage" "$R/emulators/melonds/"
chmod 755 "$R"/emulators/*/*.AppImage
PY="$APPDIR/usr/py/bin/python3"
"$PY" -m compileall -q "$R/app"

cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export PKLAB_RES_DIR="$HERE/usr/share/pklab"
export PYWEBVIEW_GUI=qt
export QT_QPA_PLATFORM="${PKLAB_QPA:-xcb}"
if [ "$(id -u)" = 0 ]; then export QTWEBENGINE_DISABLE_SANDBOX=1; fi
exec "$HERE/usr/py/bin/python3" -s -E "$HERE/usr/share/pklab/app/app.py" "$@"
EOF
chmod 755 "$APPDIR/AppRun"
cat > "$APPDIR/pklab.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=PKLab
Comment=Pokémon companion for mGBA, melonDS and Azahar
Exec=PKLab
Icon=pklab
Categories=Game;
Terminal=false
EOF
cp "$SRC/app/assets/pklab_256.png" "$APPDIR/pklab.png"
ln -sf pklab.png "$APPDIR/.DirIcon"
chmod 755 "$APPDIR"

ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL_CACHE/appimagetool" --no-appstream --runtime-file "$TOOL_CACHE/runtime-x86_64" "$APPDIR" "$STAGING/PKLab-x86_64.AppImage"
chmod 755 "$STAGING/PKLab-x86_64.AppImage"
mv -f -- "$STAGING/PKLab-x86_64.AppImage" "$OUT"
du -sh "$APPDIR" "$OUT"
sha256sum "$OUT"
