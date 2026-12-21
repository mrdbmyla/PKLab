import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import urllib.request
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import paths
import updater

REPO = "mrdbmyla/PKLab"


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def head(path, n=4):
    with open(path, "rb") as f:
        return f.read(n)


def exe_version(path):
    try:
        import marshal
        from PyInstaller.archive.readers import CArchiveReader
    except ImportError:
        return None
    pyz = CArchiveReader(path).open_embedded_archive("PYZ.pyz")
    c = pyz.extract("paths")
    c = marshal.loads(c) if isinstance(c, (bytes, bytearray)) else c
    found = [k for k in c.co_consts if isinstance(k, str) and re.fullmatch(r"\d+\.\d+\.\d+", k)]
    return found[0] if found else ""


def appimage_version(path):
    if not sys.platform.startswith("linux"):
        return None
    with tempfile.TemporaryDirectory() as d:
        subprocess.run([os.path.abspath(path), "--appimage-extract", "usr/share/pklab/app/paths.py"], cwd=d,
                       capture_output=True, timeout=120, env=dict(os.environ, APPIMAGE_EXTRACT_AND_RUN="1"))
        p = os.path.join(d, "squashfs-root", "usr", "share", "pklab", "app", "paths.py")
        if not os.path.isfile(p):
            return ""
        m = re.search(r'APP_VERSION = "([\d.]+)"', open(p, encoding="utf-8").read())
        return m.group(1) if m else ""


def check_zip(path, version):
    errors = []
    with zipfile.ZipFile(path) as zf:
        man = json.loads(zf.read("manifest.json").decode("utf-8"))
        if paths.ver_tuple(str(man.get("version"))) != paths.ver_tuple(version):
            errors.append(f"{updater.ZIP_NAME} : version {man.get('version')} au lieu de {version}")
        files = man.get("files") or {}
        if not files:
            errors.append(f"{updater.ZIP_NAME} : manifeste vide")
        names = set(zf.namelist())
        for rel, h in files.items():
            if not updater.allowed_path(rel) or rel not in names:
                errors.append(f"{updater.ZIP_NAME} : fichier refusé {rel}")
            elif hashlib.sha256(zf.read(rel)).hexdigest() != str(h).lower():
                errors.append(f"{updater.ZIP_NAME} : empreinte fausse {rel}")
    return errors


def check_notes(text):
    errors = []
    bullets = [ln for ln in text.splitlines() if ln.strip().startswith("- ")]
    if not bullets:
        errors.append("notes : aucune ligne « - »")
    plain = re.sub(r"Pok[ée](mon|dex|ball)", "", text, flags=re.I)
    if re.search(r"[éèàùçê]|\b(le|la|les|des|une|est|pour|avec|dans)\b", plain, re.I):
        errors.append("notes : texte français détecté (les notes doivent être en anglais)")
    if "pklab:optional" in text:
        errors.append("notes : contient pklab:optional (la mise à jour ne sera pas obligatoire)")
    return errors


def check_folder(folder, version, notes_text=None):
    errors, warnings = [], []
    exe = os.path.join(folder, updater.EXE_NAME)
    img = os.path.join(folder, updater.APPIMAGE_NAME)
    zp = os.path.join(folder, updater.ZIP_NAME)
    for path, magic in ((exe, b"MZ"), (img, b"\x7fELF")):
        name = os.path.basename(path)
        if not os.path.isfile(path):
            errors.append(f"{name} absent : les joueurs concernés réessaieraient sans fin")
            continue
        if head(path, len(magic)) != magic:
            errors.append(f"{name} : format invalide")
        if os.path.getsize(path) < updater.MIN_EXE_SIZE:
            errors.append(f"{name} : trop petit ({os.path.getsize(path)} octets)")
        if os.path.getsize(path) > updater.MAX_EXE_SIZE:
            errors.append(f"{name} : trop gros ({os.path.getsize(path)} octets)")
        found = (exe_version if magic == b"MZ" else appimage_version)(path)
        if found is None:
            warnings.append(f"{name} : version interne NON vérifiée sur cette machine")
        elif found != version:
            errors.append(f"{name} : version interne {found or '?'} au lieu de {version}")
    if os.path.isfile(zp):
        errors += check_zip(zp, version)
    if notes_text is not None:
        errors += check_notes(notes_text)
    return errors, warnings


def check_online(folder, version, fetch=None):
    fetch = fetch or (lambda url: json.load(urllib.request.urlopen(urllib.request.Request(
        url, headers={"User-Agent": "PKLab", "Accept": "application/vnd.github+json"}), timeout=15)))
    rel = fetch(f"https://api.github.com/repos/{REPO}/releases/latest")
    errors = []
    tag = str(rel.get("tag_name") or "").lstrip("vV.")
    if paths.ver_tuple(tag) != paths.ver_tuple(version):
        errors.append(f"release en ligne : {tag or '?'} au lieu de {version}")
    assets = {a.get("name"): str(a.get("digest") or "") for a in rel.get("assets") or []}
    for name in (updater.EXE_NAME, updater.APPIMAGE_NAME, updater.ZIP_NAME):
        local = os.path.join(folder, name)
        if name not in assets:
            if name != updater.ZIP_NAME or os.path.isfile(local):
                errors.append(f"release en ligne : {name} manquant")
            continue
        if not assets[name].startswith("sha256:"):
            errors.append(f"release en ligne : {name} sans empreinte")
        elif os.path.isfile(local) and assets[name][7:].lower() != sha256(local):
            errors.append(f"release en ligne : {name} différent du fichier local")
    errors += check_notes(str(rel.get("body") or ""))
    return errors


def main(argv=None):
    ap = argparse.ArgumentParser(description="Vérifie une release PKLab avant ou après publication.")
    ap.add_argument("folder")
    ap.add_argument("--version", default=paths.APP_VERSION)
    ap.add_argument("--notes")
    ap.add_argument("--online", action="store_true")
    a = ap.parse_args(argv)
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")
    notes = open(a.notes, encoding="utf-8").read() if a.notes else None
    errors, warnings = check_folder(a.folder, a.version, notes)
    if a.online:
        errors += check_online(a.folder, a.version)
    for w in warnings:
        print("ATTENTION", w)
    for e in errors:
        print("ERREUR", e)
    print("RELEASE OK" if not errors else f"RELEASE REFUSÉE ({len(errors)} erreur(s))")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
