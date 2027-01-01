set -euo pipefail
log="$(mktemp)"
trap 'rm -f "$log"' EXIT
cargo "$@" 2>&1 | tee "$log" || {
  result=$?
  python3 - "$log" <<'PY'
import pathlib, re, sys
lines = pathlib.Path(sys.argv[1]).read_text(errors="replace").splitlines()
starts = [i for i, line in enumerate(lines) if re.search(r"^error|panicked at|^test .* FAILED|fatal error:|^Caused by:", line)]
for i in starts[:8] or [max(0, len(lines) - 12)]:
    text = "\n".join(lines[i:i + 12])[:1800]
    print("::error::" + text.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A"))
PY
  exit "$result"
}
