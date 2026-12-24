import json
import shutil
import subprocess
import sys
import time
import zipfile

from update_banc import ROOT, TOOL, WORK, Pilot, tree
from update_passage import LOADER
import check_release
import make_update
import paths

NOTES = ("- Fixed things", "Fixed", "- Corrigé un bug", "- Pokémon fix\n- Pokédex", "- x\npklab:optional", "", "* x",
         "- Works avec that", "- LES", "- lesson", "- Pokemon ball été")


def main(app):
    place = WORK / "livraison"
    shutil.rmtree(place, ignore_errors=True)
    place.mkdir(parents=True)
    exe, light = place / "PKLab.exe", place / "PKLab-maj.zip"
    done = subprocess.run([TOOL, "exe", app, LOADER, ROOT, "2.0.0", exe], capture_output=True, encoding="utf-8")
    print(done.stdout.strip(), done.stderr.strip(), f"({exe.stat().st_size / 2 ** 20:.1f} Mio)")
    names = make_update.resource_files()
    with zipfile.ZipFile(exe) as zf:
        assert zf.testzip() is None
        packed = [n[10:] for n in zf.namelist() if n.startswith("pklab_res/")]
    assert packed == names + ["app/assets/app_icon.ico"]
    print(len(packed), "ressources, même liste et même ordre que make_update.py")
    subprocess.run([TOOL, "maj", ROOT, paths.APP_VERSION, "2.0.0", light], check=True, capture_output=True)
    assert check_release.check_zip(light, "2.0.0") == []
    with zipfile.ZipFile(light) as zf:
        assert list(json.loads(zf.read("manifest.json"))["files"]) == names
    print("zip léger fait par Rust accepté par check_release.py")
    for text in NOTES:
        (place / "notes.txt").write_text(text, encoding="utf-8")
        done = subprocess.run([TOOL, "verifier", place, "2.0.0", place / "notes.txt"], capture_output=True, encoding="utf-8")
        found = [line[7:] for line in done.stdout.splitlines() if line.startswith("ERREUR notes")]
        assert found == check_release.check_notes(text), (text, found)
    print(len(NOTES), "notes jugées comme check_release.py")
    base = place / "base"
    base.mkdir()
    pilot = Pilot()
    for label in ("première", "suivante"):
        begin = time.monotonic()
        assert pilot(op="extrait", base=str(base), exe=str(exe), version="2.0.0")["result"] == "ok"
        print(f"extraction {label} : {time.monotonic() - begin:.2f} s")
    pilot.close()
    root = next(base.glob("moteur/2.0.0-*/pklab_res"))
    same = {rel: data for rel, data in tree(root).items() if data != ""}
    assert same == {rel: (ROOT / rel).read_bytes() for rel in packed}
    print("ressources extraites identiques aux originaux")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))