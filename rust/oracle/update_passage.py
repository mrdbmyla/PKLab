import ast
import ctypes
import json
import os
import shutil
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from update_banc import APP, DRIVER, TOOL, WORK, Server, build_zip, tree

PLACE = WORK / "passage"
LOADER = next((Path.home() / ".cargo/registry/src").glob("*/webview2-com-sys-0.39.1/x64/WebView2Loader.dll"))
PLAYER = {"reglages.json": b'{"langue": "fr"}', "saves/jeu.sav": bytes(range(256)) * 8, "melonds/melonDS.toml": b"x",
          "roms/a.nds": b"rom"}
LIGHT = {"pklab.html": b"page legere", "data/a.json": b"{}"}
PROGRAM = '''import json, os, socket, subprocess, sys, threading, time
from pathlib import Path
from types import SimpleNamespace
import urllib.request
import osdep, paths, updater
ROOT = Path(os.environ["LOCALAPPDATA"])
PREFIX = os.environ.get("ESSAI_API", "")[:-7] + "/py"


def note(event, detail=""):
    with open(ROOT / "journal.txt", "a", encoding="utf-8") as f:
        f.write(json.dumps({"version": paths.APP_VERSION, "event": event, "detail": detail, "langage": "python"}) + "\\n")


real_connect, real_open = socket.socket.connect, urllib.request.urlopen


def connect(self, address):
    if address[0] != "127.0.0.1":
        raise RuntimeError("adresse exterieure")
    return real_connect(self, address)


def opened(request, *args, **kwargs):
    url = request.full_url
    for public, name in (("https://api.github.com", "/api"), ("https://github.com", "/site")):
        if url.startswith(public):
            url = PREFIX + name + url[len(public):]
    assert url.startswith("http://127.0.0.1:"), url
    return real_open(urllib.request.Request(url, headers=dict(request.header_items())), *args, **kwargs)


socket.socket.connect, urllib.request.urlopen = connect, opened
APP_VERSION = paths.CURRENT_VERSION
UPDATE_REPO, UPDATE_INFO, LIGHT_PENDING = "mrdbmyla/PKLab", {}, {}
IS_WIN, CURRENT_EMULATOR_PROC, _COOP_HUNT = True, None, None
STATE = SimpleNamespace(log=lambda text: note("journal", text))
shiny4 = SimpleNamespace(active=lambda: False)


def stop_emulator():
    note("sortie")


#FONCTIONS#


def main():
    if "--update-guard" in sys.argv:
        i = sys.argv.index("--update-guard")
        note("garde", sys.argv[i + 2])
        updater.run_guard(int(sys.argv[i + 1]), sys.argv[i + 2])
        note("garde finie", sys.argv[i + 2])
        return
    updater.cleanup_old_exe()
    alone = socket.socket()
    alone.bind(("127.0.0.1", int(os.environ["ESSAI_PORT"])))
    alone.listen()
    updater.recover()
    note("démarre", APP_VERSION)
    note("confirme", json.dumps(update_ok()))
    check = check_update()
    note("vérifie", json.dumps(check))
    if check.get("newer") and check.get("canUpdate"):
        note("installe", json.dumps(apply_update()))
    while not (ROOT / "arret").exists():
        time.sleep(0.1)


main()
'''


def run(*args, **more):
    done = subprocess.run([str(a) for a in args], capture_output=True, **more)
    assert done.returncode == 0, (args, done.stdout[-2000:], done.stderr[-3000:])


def old_exe():
    made = PLACE / "python" / "PKLab.exe"
    if made.is_file():
        return made
    source = (APP / "app.py").read_text(encoding="utf-8")
    names = {"check_update", "_game_busy", "apply_update", "update_ok", "_restart_after_update"}
    found = [ast.get_source_segment(source, n) for n in ast.parse(source).body
             if isinstance(n, ast.FunctionDef) and n.name in names]
    assert len(found) == len(names)
    build = PLACE / "construction"
    build.mkdir(parents=True, exist_ok=True)
    (build / "vieux.py").write_text(PROGRAM.replace("#FONCTIONS#", "\n\n\n".join(found)), encoding="utf-8")
    run(sys.executable, "-B", "-m", "PyInstaller", "--noconfirm", "--onefile", "--noconsole", "--name", "PKLab", "--paths", APP,
        "--distpath", made.parent, "--workpath", build / "work", "--specpath", build, "--exclude-module", "numpy",
        "--exclude-module", "PIL", build / "vieux.py", cwd=build)
    return made


def new_exe(version, behaviour="normal"):
    out = PLACE / "rust" / f"{version}-{behaviour}.exe"
    root = PLACE / "ressources" / f"{version}-{behaviour}"
    for rel, data in {"pklab.html": f"page {version}".encode(), "data/comportement.txt": behaviour.encode(),
                      "data/plein.bin": os.urandom(21 << 20), "app/assets/app_icon.ico": b"ico"}.items():
        (root / rel).parent.mkdir(parents=True, exist_ok=True)
        (root / rel).write_bytes(data)
    out.parent.mkdir(parents=True, exist_ok=True)
    run(TOOL, "exe", DRIVER, LOADER, root, version, out)
    return out.read_bytes()


def bare_exe():
    folder = PLACE / "nu"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "l.def").write_text("LIBRARY WebView2Loader.dll\nEXPORTS\nCompareBrowserVersions\n")
    (folder / "m.c").write_text("int CompareBrowserVersions(void*,void*,int*);\n"
                                "int main(){int r;CompareBrowserVersions(0,0,&r);return 0;}\n")
    sys.path.insert(0, str(APP.parent / "rust"))
    import cargo
    env = cargo.environment()
    os.environ["PATH"] = env["PATH"]
    run("dlltool", "-d", folder / "l.def", "-l", folder / "libl.a", env=env)
    run("gcc", "-mwindows", folder / "m.c", folder / "libl.a", "-o", folder / "nu.exe", env=env)
    return (folder / "nu.exe").read_bytes() + bytes(21 << 20)


class Game:
    def __init__(self, name, exe, light=True):
        self.root = PLACE / "essais" / name
        shutil.rmtree(self.root, ignore_errors=True)
        self.base = self.root / "local" / "PKLab"
        self.exe = self.root / "Bureau é" / "PKLab.exe"
        for rel, data in {**PLAYER, **(LIGHT if light else {})}.items():
            (self.base / rel).parent.mkdir(parents=True, exist_ok=True)
            (self.base / rel).write_bytes(data)
        if light:
            (self.base / "maj_installee.json").write_text(json.dumps(
                {"version": "1.0.8", "min_exe": "1.0.7", "files": sorted(LIGHT)}))
        (self.root / "temp").mkdir()
        self.exe.parent.mkdir()
        self.exe.write_bytes(exe)
        self.server = Server()
        holder = Server()
        self.port = holder.port
        holder.http.shutdown()
        holder.http.server_close()

    def publish(self, version, assets):
        self.server.release("/py", version, assets, site="https://github.com")
        self.server.release("/rs", version, assets)

    def start(self):
        (self.root / "local" / "arret").unlink(missing_ok=True)
        env = {k: v for k, v in os.environ.items() if not k.startswith(("PKLAB", "_PYI", "_MEI"))}
        url = self.server.url
        env.update(LOCALAPPDATA=str(self.root / "local"), TEMP=str(self.root / "temp"), TMP=str(self.root / "temp"),
                   ESSAI_API=url + "/rs/api", ESSAI_SITE=url + "/rs/site", ESSAI_PORT=str(self.port), ESSAI_AUTO="1")
        subprocess.Popen([str(self.exe)], env=env, creationflags=0x08000000, stdin=subprocess.DEVNULL,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def events(self):
        path = self.root / "local" / "journal.txt"
        lines = path.read_text(encoding="utf-8").splitlines() if path.exists() else []
        return [json.loads(line) for line in lines]

    def wait(self, count, event, version, limit=90):
        end = time.monotonic() + limit
        while time.monotonic() < end:
            if sum((e["event"], e["version"]) == (event, version) for e in self.events()) >= count:
                return
            time.sleep(0.1)
        raise AssertionError((self.root.name, event, version, self.events()))

    def stop(self):
        (self.root / "local" / "arret").write_text("")
        end = time.monotonic() + 40
        while time.monotonic() < end:
            try:
                for path in self.exe.parent.iterdir():
                    os.rename(path, path)
                    with open(path, "r+b"):
                        pass
                return
            except OSError:
                time.sleep(0.2)
        raise AssertionError((self.root.name, "processus encore ouvert"))

    def check(self, exe, clean=True):
        assert self.exe.read_bytes() == exe, (self.root.name, "exe")
        now = tree(self.base)
        assert {rel: now.get(rel) for rel in PLAYER} == PLAYER, (self.root.name, "fichiers du joueur")
        if clean:
            names = sorted(p.name for p in self.exe.parent.iterdir())
            assert names == ["PKLab.exe"], names
        return now

    def path(self):
        return " > ".join(f"{e['langage']} {e['version']} {e['event']}" for e in self.events()
                          if e["event"] in ("démarre", "installe", "garde", "garde finie"))


def main():
    ctypes.windll.kernel32.SetErrorMode(0x8003)
    shutil.rmtree(PLACE / "essais", ignore_errors=True)
    old = old_exe().read_bytes()
    first, second = new_exe("2.0.0"), new_exe("2.0.1")
    crash, crash2, mute, bare = new_exe("2.0.0", "plante"), new_exe("2.0.1", "plante"), new_exe("2.0.0", "muet"), bare_exe()

    def forward():
        game = Game("suite", old)
        page = {"pklab.html": b"page 2.0.0"}
        game.publish("2.0.0", {"PKLab.exe": first, "PKLab-maj.zip": build_zip(page, "2.0.0", "2.0.0")})
        game.start()
        game.wait(1, "vérifie", "2.0.0")
        game.wait(1, "garde finie", "1.0.7")
        time.sleep(3)
        now = game.check(first)
        assert not {"pklab.html", "maj_installee.json", "data/a.json"} & set(now), sorted(now)
        game.stop()
        game.publish("2.0.1", {"PKLab.exe": second})
        game.start()
        game.wait(1, "vérifie", "2.0.1")
        game.wait(1, "garde finie", "2.0.0")
        time.sleep(3)
        game.check(second)
        game.stop()
        game.start()
        game.wait(2, "vérifie", "2.0.1")
        engines = {p.name for p in (game.base / "moteur").iterdir()}
        assert len(engines) == 1 and engines.pop().startswith("2.0.1-"), engines
        game.stop()
        times = [e["detail"] for e in game.events() if e["event"] == "ressources prêtes"]
        return f"{game.path()} | extraction {times} ms"

    def back(name, start, version, bad, bad_version, limit=90):
        game = Game(name, start, light=False)
        game.publish(bad_version, {"PKLab.exe": bad})
        game.start()
        game.wait(1, "garde finie", version, limit)
        game.wait(2, "vérifie", version)
        checks = [json.loads(e["detail"]) for e in game.events() if e["event"] == "vérifie" and e["version"] == version]
        assert [c["canUpdate"] for c in checks] == [True, False], checks
        time.sleep(1)
        now = game.check(start, clean=False)
        assert json.loads(now["maj_rejet.json"]) == {"version": bad_version}
        game.stop()
        return game.path()

    def trap():
        game = Game("piege", old, light=False)
        page = {"pklab.html": b"page 2.0.0"}
        game.publish("2.0.0", {"PKLab.exe": first, "PKLab-maj.zip": build_zip(page, "2.0.0", "1.0.7")})
        game.start()
        game.wait(1, "installe", "1.0.7")
        game.stop()
        game.start()
        game.wait(2, "vérifie", "1.0.7")
        last = json.loads([e for e in game.events() if e["event"] == "vérifie"][-1]["detail"])
        assert last["newer"] is False and last["version"] == "2.0.0"
        game.check(old)
        game.stop()
        return "l'exe Python reste en place et se croit en 2.0.0 : jamais mis à jour"

    cases = {"Python > Rust > Rust suivant > relance": forward,
             "Rust qui plante, retour à Python": lambda: back("plante", old, "1.0.7", crash, "2.0.0"),
             "exe sans sa DLL (import direct), retour à Python": lambda: back("nu", old, "1.0.7", bare, "2.0.0"),
             "Rust muet 180 s, retour à Python": lambda: back("muet", old, "1.0.7", mute, "2.0.0", 260),
             "Rust suivant qui plante, retour à Rust": lambda: back("plante2", first, "2.0.0", crash2, "2.0.1"),
             "PIÈGE zip léger avec min_exe trop bas": trap}
    failed = 0
    with ThreadPoolExecutor(3) as pool:
        for label, job in [(label, pool.submit(work)) for label, work in cases.items()]:
            try:
                print(f"OK {label}\n   {job.result()}", flush=True)
            except Exception as error:
                failed += 1
                print(f"ÉCHEC {label} : {type(error).__name__} {str(error)[:3000]}", flush=True)
    for folder in (PLACE / "essais").iterdir():
        (folder / "local" / "arret").write_text("")
    return failed


if __name__ == "__main__":
    sys.exit(main())
