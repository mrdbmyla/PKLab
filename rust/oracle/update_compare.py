import datetime
import io
import ipaddress
import json
import os
import shutil
import ssl
import stat
import struct
import sys
import tempfile
import time
import zipfile
from pathlib import Path
from unittest import mock

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import NameOID

from update_banc import REPO, Pilot, Server, app_functions, build_zip, digest, reroute, tree
import paths
import updater

OLD = {"pklab.html": b"old html", "data/a.json": b"old data", "data/gone.json": b"old removed"}
NEW = {"pklab.html": b"new html", "data/a.json": b"new data", "data/new.json": b"new" * 9000}
KEEP = {"reglages.json": b"{}", "saves/a.sav": b"\x01" * 64, "melonds/melonDS.toml": b"x"}
MZ = b"MZ" + bytes(range(256)) * 400


def fresh(folder, light="1.0.8"):
    shutil.rmtree(folder, ignore_errors=True)
    for rel, data in {**KEEP, **(OLD if light else {})}.items():
        path = folder / "base" / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    if light:
        record = {"version": light, "min_exe": "1.0.7", "files": sorted(OLD)}
        (folder / "base" / "maj_installee.json").write_text(json.dumps(record))
    (folder / "PKLab.exe").write_bytes(b"MZ old")


def python(work, folder, updatable=True, appimage=False, version="1.0.7", minimum=1000):
    base = str(folder / "base").replace("\\", "/")
    exe = str(folder / "PKLab.exe")
    changed = [mock.patch.object(paths, "UPDATABLE", updatable), mock.patch.object(paths, "BASE_DIR", base),
               mock.patch.object(paths, "MAJ_FILE", os.path.join(base, "maj_installee.json")),
               mock.patch.object(paths, "APP_VERSION", version), mock.patch.object(paths, "FROZEN", True),
               mock.patch.object(paths, "APPIMAGE", exe if appimage else ""),
               mock.patch.object(sys, "executable", exe), mock.patch.object(updater, "MIN_EXE_SIZE", minimum)]
    for patch in changed:
        patch.start()
    try:
        return work()
    except Exception as error:
        return f"EXCEPTION {type(error).__name__}"
    finally:
        for patch in changed:
            patch.stop()


class Compare:
    def __init__(self, root):
        self.root = Path(root)
        self.server = Server()
        self.rust = Pilot()
        self.count = 0
        self.gaps = []
        self.failures = []

    def both(self, label, work, order, prepare=None, light="1.0.8", gap=None, **settings):
        results = []
        for kind in ("python", "rust"):
            folder = self.root / kind
            fresh(folder, light)
            if prepare:
                prepare(folder)
            before = tree(folder)
            if kind == "python":
                result = python(work, folder, **settings)
            else:
                result = self.rust(base=str(folder / "base"), exe=str(folder / "PKLab.exe"),
                                   version=settings.get("version", "1.0.7"), min=settings.get("minimum", 1000),
                                   updatable=settings.get("updatable", True), appimage=settings.get("appimage", False),
                                   **order)["result"]
            after = tree(folder)
            results.append((result, after, before))
        self.count += 1
        (py, py_tree, before), (rs, rs_tree, _) = results
        if gap:
            if (py, py_tree) == (rs, rs_tree) or not gap(py, rs, rs_tree == before):
                self.failures.append((label, "écart inattendu", py, rs))
            text = py if isinstance(py, str) else json.dumps(py, ensure_ascii=False)
            self.gaps.append(f"{label} : Python {text}")
        elif json.dumps(py) != json.dumps(rs):
            self.failures.append((label, py, rs))
        elif py_tree != rs_tree:
            self.failures.append((label, sorted(set(py_tree.items()) ^ set(rs_tree.items()))[:6]))

    def light(self, label, data, expected="9.9.9", wanted=None, url=None, **more):
        url = url or self.server.put("/maj.zip", data)
        wanted = digest(data) if wanted is None else wanted
        self.both(label, lambda: updater.apply_light_update(url, wanted, expected),
                  dict(op="legere", url=url, digest=wanted, expected=expected), **more)

    def exe(self, label, data, wanted=None, url=None, **more):
        url = url or self.server.put("/PKLab.exe", data)
        wanted = digest(data) if wanted is None else wanted

        def work():
            updater.PROGRESS.update(done=0, total=0)
            return {"result": updater.apply_exe_update(url, wanted), "progress": dict(updater.PROGRESS)}
        self.both(label, work, dict(op="exe", url=url, digest=wanted), **more)


def damaged(data, offset, value, mark=b"PK\x01\x02", rel=b"data/new.json"):
    data = bytearray(data)
    at = data.index(mark)
    while not data[at + 46:].startswith(rel):
        at = data.index(mark, at + 4)
    data[at + offset:at + offset + 4] = struct.pack("<I", value)
    return bytes(data)


def refused(py, rs, unchanged):
    return unchanged and rs["ok"] is False


def spoiled():
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as zf:
        zf.writestr("manifest.json", "{")
    return out.getvalue()


def light_cases(c):
    good = build_zip(NEW)
    c.light("nominal", good)
    c.light("nominal, première fois", good, light=None)
    c.light("non compressé", build_zip(NEW, method=zipfile.ZIP_STORED))
    c.light("installation non modifiable", good, updatable=False)
    for wanted in ("", "sha1:abc", "sha256:", "sha256:" + "x" * 64, "sha256:" + "0" * 63):
        c.light(f"empreinte {wanted[:9]!r}", good, wanted=wanted)
    c.light("empreinte fausse", good, wanted="sha256:" + "0" * 64)
    c.light("empreinte en majuscules", good, wanted="sha256:" + digest(good)[7:].upper())
    c.light("autre version", good, expected="9.9.8")
    c.light("version plus ancienne installée quand même", build_zip(NEW, version="0.5.0"), expected="0.5.0")
    c.light("exe trop vieux", build_zip(NEW, min_exe="2.0.0"))
    c.light("version nombre", build_zip(NEW, version=9.5), expected="9.5")
    c.light("sans fichiers", build_zip({}))
    c.light("pas un zip", b"PK\x03\x04 rien")
    c.light("vide", b"")
    c.light("tronqué puis signé", good[:-30])
    c.light("sans manifeste", build_zip(NEW)[:40])
    c.light("manifeste illisible", spoiled())
    c.light("manifeste texte", build_zip(NEW, manifest=lambda m: "{"), gap=refused)
    for rel in ("../evade.txt", "data/../../evade.txt", "/abs.txt", "C:/abs.txt", "data\\..\\evade.txt",
                "data/a.json:flux", "data//a", "data/", "autre/a", "maj_garde.json", "PKLab.exe", "pklab.html/x",
                "DATA/a.json", "//serveur/partage/a", "data/./a"):
        c.light(f"chemin {rel}", build_zip({**NEW, rel: b"mal"}))
    c.light("fichier annoncé absent", build_zip(NEW, manifest=lambda m: {**m, "files": {**m["files"], "data/z": "0"}}))
    c.light("empreinte de fichier fausse",
            build_zip(NEW, manifest=lambda m: {**m, "files": {**m["files"], "data/a.json": "0" * 64}}))
    c.light("empreinte de fichier en majuscules",
            build_zip(NEW, manifest=lambda m: {**m, "files": {k: v.upper() for k, v in m["files"].items()}}))
    c.light("fichier en trop ignoré", build_zip(NEW, extra=[("../evade.txt", b"mal"), ("data/libre", b"x")]))
    link = zipfile.ZipInfo("data/lien")
    link.create_system, link.external_attr = 3, (stat.S_IFLNK | 0o777) << 16
    target = b"C:/Windows/win.ini"
    c.light("lien symbolique écrit comme un fichier", build_zip(NEW, extra=[(link, target)], manifest=lambda m: {
        **m, "files": {**m["files"], "data/lien": digest(target)[7:]}}))
    c.light("conflit fichier et dossier", build_zip({**NEW, "data/x": b"1", "data/x/y": b"2"}))
    many = {f"data/{i % 7}/{i}.json": os.urandom(50) for i in range(300)}
    c.light("300 fichiers", build_zip(many))
    c.light("accents", build_zip({**NEW, "data/é à.json": b"1"}))
    for name, broken in (("taille annoncée trop petite", damaged(good, 24, 5)),
                         ("taille annoncée énorme", damaged(good, 24, 0xFFFFFFF0)),
                         ("contrôle faux", damaged(good, 16, 1)), ("position hors du fichier", damaged(good, 42, 0x7FFFFFFF))):
        c.light(name, broken, gap=refused)
    c.light("manifeste liste", build_zip(NEW, manifest=lambda m: [m]), gap=refused)
    c.light("fichiers en liste", build_zip(NEW, manifest=lambda m: {**m, "files": ["pklab.html"]}), gap=refused)
    for rel in ("data/a.json.", "data/a.json ", "data/COM1.txt/x", "data/A.JSON"):
        c.light(f"nom Windows {rel!r}", build_zip({**NEW, rel: b"mal"}), gap=refused)
    for rel in ("data/NUL", "data/a?b", "data/a\x01b", "data/con.json"):
        c.light(f"nom Windows {rel!r}", build_zip({**NEW, rel: b"mal"}), gap=refused)


def network_cases(c):
    good = build_zip(NEW)
    s = c.server
    s.put("/bon.zip", good)
    for status in (301, 302, 303, 307, 308):
        c.light(f"redirection {status}", good, url=s.put(f"/r{status}", b"", status, Location="/bon.zip"))
    s.routes["/boucle"] = (302, {"Location": "/boucle"}, b"")
    for i in range(14):
        s.routes[f"/saut{i}"] = (302, {"Location": f"saut{i + 1}"}, b"")
    s.put("/saut14", good)
    lost = {"boucle": s.url + "/boucle", "14 sauts": s.url + "/saut0", "404": s.url + "/absent",
            "500": s.put("/500", good, 500), "sans Location": s.put("/sans", good, 302),
            "vers un fichier": s.put("/fic", b"", 302, Location="file:///C:/Windows/win.ini"),
            "vers l'extérieur": s.put("/dehors", b"", 302, Location="https://exemple.org/maj.zip"),
            "304": s.put("/304", b"", 304), "refusé": "http://127.0.0.1:1/x"}
    for label, url in lost.items():
        c.light(f"réseau {label}", good, url=url)
        c.exe(f"réseau exe {label}", MZ, url=url)
    c.light("9 sauts", good, url=s.url + "/saut5")
    c.light("taille annoncée trop grande", good, url=s.put("/grand", good, Content_Length=str(len(good) + 500)))
    c.light("taille annoncée trop petite", good, url=s.put("/petit", good, Content_Length="100"))
    c.light("taille négative", good, url=s.put("/neg", good, Content_Length="-5"))
    c.light("sans taille", good, url=s.put("/sans_taille", good, Content_Length=None))

    def chunked(parts, end=b"0\r\n\r\n"):
        return b"".join(b"%x\r\n%s\r\n" % (len(p), p) for p in parts) + end
    pieces = [good[i:i + 777] for i in range(0, len(good), 777)]
    c.light("par morceaux", good, url=s.put("/m", chunked(pieces), Transfer_Encoding="chunked", Content_Length=None))
    c.light("morceaux coupés", good,
            url=s.put("/mc", chunked(pieces)[:-60], Transfer_Encoding="chunked", Content_Length=None))
    c.light("morceaux faux", good, url=s.put("/mf", b"zz\r\n", Transfer_Encoding="chunked", Content_Length=None))
    c.exe("exe taille annoncée trop grande", MZ, url=s.put("/eg", MZ, Content_Length=str(len(MZ) + 500)))
    c.exe("exe sans taille", MZ, url=s.put("/es", MZ, Content_Length=None))
    c.exe("exe par morceaux", MZ, url=s.put("/em", chunked([MZ]), Transfer_Encoding="chunked", Content_Length=None))
    big = b"MZ" + bytes(5 << 20)
    with mock.patch.object(updater, "MAX_ZIP", 150 << 20):
        c.light("zip au-dessus de 150 Mio", b"", wanted=digest(b"x"), url=s.put("/enorme", bytes((150 << 20) + 1)))
    c.exe("exe de 5 Mio", big)
    seen = {agent for _, agent, _ in s.seen}
    assert seen == {"PKLab"}, seen


def certificate(folder, address="127.0.0.1", issuer=None, authority=False):
    key = ec.generate_private_key(ec.SECP256R1())
    subject = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, f"essai {address}")])
    now, day = datetime.datetime.now(datetime.timezone.utc), datetime.timedelta(days=1)
    builder = (x509.CertificateBuilder().subject_name(subject).issuer_name(issuer[0].subject if issuer else subject)
               .public_key(key.public_key()).serial_number(x509.random_serial_number())
               .not_valid_before(now - day).not_valid_after(now + day)
               .add_extension(x509.BasicConstraints(ca=authority, path_length=None), True))
    if not authority:
        names = x509.SubjectAlternativeName([x509.IPAddress(ipaddress.ip_address(address))])
        builder = builder.add_extension(names, False)
    made = builder.sign(issuer[1] if issuer else key, hashes.SHA256())
    path = folder / f"{made.serial_number:x}.pem"
    pem = serialization.Encoding.PEM
    path.write_bytes(key.private_bytes(pem, serialization.PrivateFormat.PKCS8, serialization.NoEncryption())
                     + made.public_bytes(pem))
    return made, key, path


def secure_cases(c):
    good = build_zip(NEW)
    plain = c.rust
    trusted = c.root / "racines.pem"
    root = certificate(c.root, "127.0.0.9", authority=True)
    shutil.copy(root[2], trusted)
    for label, chain, valid in (("valable", certificate(c.root, "127.0.0.1", issuer=root), True),
                                ("autosigné", certificate(c.root, "127.0.0.1"), False),
                                ("autre nom", certificate(c.root, "127.0.0.2", issuer=root), False)):
        server = Server()
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(chain[2])
        server.http.socket = context.wrap_socket(server.http.socket, server_side=True)
        server.put("/maj.zip", good)
        with mock.patch.dict(os.environ, {"SSL_CERT_FILE": str(trusted)}):
            c.rust = Pilot()
            before = c.count
            c.light(f"HTTPS, certificat {label}", good, url=f"https://127.0.0.1:{server.port}/maj.zip")
            answer = c.rust(op="legere", base=str(c.root), exe="x", version="1", url=f"https://127.0.0.1:{server.port}/maj.zip",
                            digest="sha256:" + "0" * 64)["result"]
            assert ("empreinte" in answer["error"]) == valid and c.count == before + 1, (label, answer)
            c.rust.close()
    c.rust = plain


def exe_cases(c):
    c.exe("nominal", MZ)
    for wanted in ("", "sha1:x"):
        c.exe(f"empreinte {wanted!r}", MZ, wanted=wanted)
    for wanted in ("sha256:", "sha256:" + "0" * 64):
        c.exe(f"empreinte {wanted[:9]!r} {len(wanted)}", MZ, wanted=wanted)
    c.exe("empreinte en majuscules", MZ, wanted="sha256:" + digest(MZ)[7:].upper())
    c.exe("trop petit", MZ, minimum=len(MZ) + 1)
    c.exe("mauvais format", b"\x7fELF" + MZ)
    c.exe("vide", b"", minimum=0)
    c.exe("non modifiable", MZ, updatable=False)
    c.exe("AppImage", b"\x7fELF" + MZ, updatable=False, appimage=True)
    c.exe("AppImage reçoit un exe", MZ, updatable=False, appimage=True)
    c.exe("restes d'avant", MZ, prepare=lambda f: [(f / f"PKLab.exe{e}").write_bytes(b"reste") for e in (".new", ".old")])
    c.exe(".new est un dossier", MZ, prepare=lambda f: (f / "PKLab.exe.new").mkdir())
    c.exe(".old est un dossier", MZ, prepare=lambda f: (f / "PKLab.exe.old").mkdir())
    held = []

    def hold(name):
        return lambda f: held.append(open(f / name, "rb"))
    c.exe("exe ouvert par un autre programme", MZ, prepare=hold("PKLab.exe"))
    for file in held:
        file.close()
    held.clear()
    c.light("page ouverte par un autre programme", build_zip(NEW), prepare=hold("base/pklab.html"))
    for file in held:
        file.close()


def check_cases(c):
    s = c.server
    zipped, exe = build_zip(NEW), MZ
    names = {updater.ZIP_NAME: zipped, updater.EXE_NAME: exe, updater.APPIMAGE_NAME: b"\x7fELF"}

    def run(label, change=None, raw=None, version="2.0.0", status=200, gap=None, prepare=None, **settings):
        def work():
            info = {}
            space = app_functions("check_update", UPDATE_REPO=REPO, UPDATE_INFO=info, APP_VERSION=paths._light_version(), json=json,
                                  updater=updater, paths=paths)
            with mock.patch("urllib.request.urlopen", reroute(s.url + "/py")):
                result = space["check_update"]()
            part = [[a["url"], a["digest"], a["version"]] if a else None
                    for a in (info.get("zip"), info.get("exe"), info.get("appimage"))]
            text = json.dumps({"result": result, "page": info.get("url", ""), "zip": part[0], "exe": part[1],
                               "appimage": part[2]})
            return json.loads(text.replace("https://github.com", "SITE"))
        for prefix, site in (("/py", "https://github.com"), ("/rs", None)):
            answer = s.release(prefix, version, names, site=site)
            answer = change(answer) or answer if change else answer
            body = json.dumps(answer).encode() if raw is None else raw
            s.put(f"{prefix}/api/repos/{REPO}/releases/latest", body, status)
        ask = c.rust

        def rust(**order):
            answer = ask(**order)
            return json.loads(json.dumps(answer).replace(s.url + "/rs/site", "SITE"))
        c.rust = rust
        try:
            c.both(label, work, dict(op="verifie", api=s.url + "/rs/api", site=s.url + "/rs/site"), prepare=prepare, gap=gap,
                   **settings)
        finally:
            c.rust = ask

    run("nouvelle version")
    run("AppImage", updatable=False, appimage=True)
    run("non modifiable", updatable=False)
    for version in ("1.0.8", "1.0.7", "0.9", "1.0", "1.0.8.1", "1.0.10", "V.3", ""):
        run(f"version {version!r}", version=version)
    run("facultative", lambda a: a.update(body="- x\npklab:optional"))
    run("notes", lambda a: a.update(body="- un\r\n * deux  \n-non\n- trois\u2028- quatre\x0b- cinq\x85- six\n- sept\n- "))
    run("champs absents", raw=b"{}")
    run("champs nuls", lambda a: a.update(tag_name=None, body=None, html_url=None, assets=None))
    run("étiquette nombre", lambda a: a.update(tag_name=3))
    run("sans empreinte", lambda a: [x.pop("digest") for x in a["assets"]] and None)
    run("empreinte sha1", lambda a: [x.update(digest="sha1:a") for x in a["assets"]] and None)
    run("adresse étrangère", lambda a: [x.update(browser_download_url="https://exemple.org/x") for x in a["assets"]] and None)
    run("page étrangère", lambda a: a.update(html_url="https://exemple.org"))
    run("illisible", raw=b"<html>")
    for status in (404, 403, 500):
        run(f"statut {status}", status=status)
    for rejected in ("2.0.0", "1.9", "3", "", 5):
        run(f"version refusée {rejected!r}", prepare=lambda f: (f / "base" / "maj_rejet.json").write_text(
            json.dumps({"version": rejected})))
    run("réponse liste", raw=b"[]", gap=lambda py, rs, _: (py, rs["result"]["ok"]) == ("EXCEPTION AttributeError", False))


def state_cases(c):
    def recorded(value):
        return lambda f: (f / "base" / "maj_installee.json").write_bytes(value)
    order = dict(op="version")
    for label, value in {"correct": b'{"version":"1.0.8","min_exe":"1.0.7"}', "exe trop vieux": b'{"version":"1.0.8","min_exe":"1.1"}',
                         "dépassé": b'{"version":"1.0.7"}', "vide": b"", "liste": b"[]", "sans version": b"{}",
                         "version nombre": b'{"version":2}', "version vide": b'{"version":""}', "min nul": b'{"version":"2","min_exe":null}',
                         "min nombre": b'{"version":"2","min_exe":1.5}'}.items():
        c.both(f"version installée, {label}", paths._light_version, order, prepare=recorded(value))
    c.both("données sans fiche", paths._light_version, order, prepare=lambda f: (f / "base" / "maj_installee.json").unlink())
    c.both("aucune mise à jour légère", paths._light_version, order, light=None)
    now = time.time()
    for label, guard in {"sans garde": None, "garde active": now, "garde périmée": now - 700, "garde future": now + 90}.items():
        def prepare(f, guard=guard):
            for end in (".old", ".new", ".bad"):
                (f / f"PKLab.exe{end}").write_bytes(b"x")
            if guard:
                (f / "base" / "maj_garde.json").write_text(json.dumps({"t": guard, "version": "2"}))
        c.both(f"nettoyage, {label}", updater.cleanup_old_exe, dict(op="nettoie"), prepare=prepare)


def main():
    begin = time.monotonic()
    with tempfile.TemporaryDirectory(dir=os.environ.get("TEMP")) as root:
        c = Compare(root)
        for cases in (light_cases, exe_cases, network_cases, secure_cases, check_cases, state_cases):
            before = c.count
            cases(c)
            print(f"{cases.__name__} : {c.count - before} scénarios", flush=True)
        c.rust.close()
    print(f"{c.count} scénarios, {c.count - len(c.gaps)} identiques, {len(c.gaps)} écarts voulus "
          f"({time.monotonic() - begin:.0f} s) :")
    for gap in c.gaps:
        print("  écart :", gap)
    for failure in c.failures:
        print("ÉCHEC", failure)
    return len(c.failures)


if __name__ == "__main__":
    sys.exit(main())
