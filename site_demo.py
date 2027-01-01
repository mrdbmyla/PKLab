import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
SITE = ROOT / "site_pklab"
FILES = ("i18n_en.js", "i18n_es.js", "social.js", "tuto.js", "gamepad.js", "social.css", "dpm.css", "tuto.css", "move_pp.json", "held_items.json", "fiche/vg_5.json")
FOLDERS = ("fonts", "ui", "hd", "snaps", "fonds", "tuto")
POLICY = "default-src 'self' 'unsafe-inline' data: blob:; connect-src 'self' blob:; object-src 'none'; form-action 'none'"
HEAD = f"""<head>
<meta http-equiv="Content-Security-Policy" content="{POLICY}">
<meta name="robots" content="noindex">
<script src="../js/demo-app.js"></script>
<style>
#demoJeu {{ position: absolute; top: 0; left: var(--demo-bande, 0px); width: calc(100% - 2 * var(--demo-bande, 0px)); height: 100%; object-fit: contain; image-rendering: pixelated; }}
#demoJeu[hidden] {{ display: none; }}
body[data-demo-cible="master_ball"] [data-cheat="master_ball"], body[data-demo-cible="exp_share"] [data-cheat="exp_share"] {{ outline: 3px solid var(--accent); outline-offset: 2px; animation: demoCible 1.4s ease-in-out infinite; }}
.demo-appui {{ transform: scale(.94); }}
@keyframes demoCible {{ 50% {{ outline-offset: 6px; }} }}
@media (prefers-reduced-motion: reduce) {{ body[data-demo-cible] [data-cheat] {{ animation: none; }} }}
</style>"""


def page(source):
    if source.count("<head>") != 1:
        raise SystemExit("pklab.html : balise head introuvable ou multiple")
    text = re.sub(r"\?t=\$\{Date\.now\(\)\}", "", source)
    text = re.sub(r"(?<=[\"'`(])/data/", "data/", text)
    text = re.sub(r"(?<=[\"'`(])/api/(?:last|state)-screen\?", "data:,", text)
    text = text.replace("<head>", HEAD, 1)
    text = re.sub(r'href="data/(\w+\.css)"', r'href="\1"', text)
    left = re.findall(r".{30}(?<![\w.])/data/.{20}", text)
    if left:
        raise SystemExit(f"Chemins absolus restants : {left}")
    return text


def asset(text):
    return re.sub(r"(?<=[\"'`(])/data/", "data/", text)


def build(out):
    if out.exists():
        shutil.rmtree(out)
    data = out / "data"
    data.mkdir(parents=True)
    source = (ROOT / "pklab.html").read_bytes().decode("utf-8")
    (out / "pklab.html").write_bytes(page(source).encode("utf-8"))
    shutil.copy2(ROOT / "favicon.png", out / "favicon.png")
    for name in FILES:
        target = (out if name.endswith(".css") else data) / name
        target.parent.mkdir(exist_ok=True)
        body = (ROOT / "data" / name).read_bytes()
        if name.endswith((".js", ".css")):
            body = asset(body.decode("utf-8")).encode("utf-8")
        target.write_bytes(body)
    for name in FOLDERS:
        shutil.copytree(ROOT / "data" / name, data / name)
    shutil.copytree(ROOT / "boxart", out / "boxart")
    shutil.copy2(ROOT / "map_cache" / "pokeruby" / "images" / "Route101.png", SITE / "assets" / "demo" / "route101.png")
    for path in list(out.rglob("*.json")):
        name = path.relative_to(out).as_posix()
        path.with_name(path.name + ".js").write_bytes(f'(window.demoFichiers ??= {{}})["{name}"] = '.encode() + path.read_bytes().strip() + b";\n")
    files = [path for path in out.rglob("*") if path.is_file()]
    return len(files), sum(path.stat().st_size for path in files)


if __name__ == "__main__":
    count, size = build(SITE / "app")
    sys.stdout.write(f"site_pklab/app : {count} fichiers, {size / 1048576:.1f} Mo\n")
