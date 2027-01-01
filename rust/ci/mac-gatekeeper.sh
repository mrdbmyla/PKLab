set -Eeuo pipefail
trap 'echo "::error::mac-gatekeeper.sh stopped at line $LINENO"' ERR
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
broken='sealed resource|added after|modified after|no resources but|invalid signature|damaged'
one_line() {
  sed "s|$work/||g;s/%/%25/g" | awk 'NF {printf "%s%%0A", $0}'
}
judge() {
  xattr -r -w com.apple.quarantine "0083;$(printf %x "$(date +%s)");Safari;$(uuidgen)" "$1"
  xattr -p com.apple.quarantine "$1/Contents/MacOS/PKLab" >/dev/null
  { spctl --assess --type execute -vv "$1"; syspolicy_check distribution "$1"; } 2>&1 || true
}
sudo spctl --global-enable 2>/dev/null || sudo spctl --master-enable 2>/dev/null || true
echo "::notice::Gatekeeper on this runner: $(spctl --status 2>&1 || true)"
mkdir "$work/sound" "$work/tampered"
ditto "$1" "$work/sound/PKLab.app"
ditto "$1" "$work/tampered/PKLab.app"
echo added >"$work/tampered/PKLab.app/Contents/Resources/added.txt"
sound="$(judge "$work/sound/PKLab.app")"
tampered="$(judge "$work/tampered/PKLab.app")"
echo "::notice::Quarantined package: $(one_line <<<"$sound")"
echo "::notice::Same package tampered with: $(one_line <<<"$tampered")"
codesign --verify --deep --strict "$work/sound/PKLab.app"
if codesign --verify --deep --strict "$work/tampered/PKLab.app" 2>/dev/null; then echo "::error::A tampered package passed"; exit 1; fi
if grep -Eiq "$broken" <<<"$sound"; then echo "::error::macOS calls the package broken, not merely unidentified"; exit 1; fi
grep -Eiq "$broken" <<<"$tampered" || echo "::warning::The Gatekeeper tools did not single out the tampered package"
grep -q ': rejected' <<<"$sound" || echo "::warning::Gatekeeper did not reject the package on this runner"