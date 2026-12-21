import hashlib
import io
import json
import logging
import os
import re
import shutil
import threading
import urllib.request
import zipfile

import paths

ZIP_NAME = "PKLab-maj.zip"
MAX_ZIP = 150 * 1024 * 1024
ALLOWED_FILES = ("pklab.html", "mgba_gen3_bridge.lua", "mgba_gen2_bridge.lua", "favicon.png")
ALLOWED_DIRS = ("data/", "boxart/")
_LOCK = threading.Lock()
PROGRESS = {"done": 0, "total": 0}


def allowed_path(rel):
    if not rel or rel.startswith(("/", "\\")) or "\\" in rel or ":" in rel:
        return False
    parts = rel.split("/")
    if any(p in ("", ".", "..") for p in parts):
        return False
    return rel in ALLOWED_FILES or (rel.startswith(ALLOWED_DIRS) and len(parts) >= 2)


def _download(url, digest):
    req = urllib.request.Request(url, headers={"User-Agent": "PKLab", "Accept": "application/octet-stream"})
    with urllib.request.urlopen(req, timeout=60) as r:
        data = r.read(MAX_ZIP + 1)
    if len(data) > MAX_ZIP:
        raise ValueError("Fichier de mise à jour trop gros")
    if hashlib.sha256(data).hexdigest() != digest[7:].lower():
        raise ValueError("Fichier de mise à jour corrompu (empreinte différente)")
    return data


def apply_light_update(url, digest, expected_version):
    if not paths.UPDATABLE:
        return {"ok": False, "needExe": True, "error": "Mise à jour légère impossible avec cette installation"}
    if not isinstance(digest, str) or not re.fullmatch(r"sha256:[0-9a-fA-F]{64}", digest):
        return {"ok": False, "error": "Empreinte de la mise à jour absente ou invalide"}
    try:
        data = _download(url, digest)
    except Exception as e:
        msg = str(e) if isinstance(e, ValueError) else "Téléchargement impossible"
        return {"ok": False, "error": msg}
    try:
        zf = zipfile.ZipFile(io.BytesIO(data))
        man = json.loads(zf.read("manifest.json").decode("utf-8"))
    except Exception:
        return {"ok": False, "error": "Fichier de mise à jour illisible"}
    version = str(man.get("version") or "")
    min_exe = str(man.get("min_exe") or "")
    files = man.get("files") or {}
    if paths.ver_tuple(version) != paths.ver_tuple(expected_version) or not files:
        return {"ok": False, "error": "Fichier de mise à jour incohérent"}
    if paths.ver_tuple(min_exe) > paths.ver_tuple(paths.APP_VERSION):
        return {"ok": False, "needExe": True, "error": "Cette mise à jour demande le nouveau PKLab.exe"}
    names = set(zf.namelist())
    for rel, h in files.items():
        if not allowed_path(rel) or rel not in names:
            return {"ok": False, "error": "Fichier de mise à jour refusé : " + rel}
        if hashlib.sha256(zf.read(rel)).hexdigest() != str(h).lower():
            return {"ok": False, "error": "Fichier de mise à jour corrompu : " + rel}
    if not _LOCK.acquire(blocking=False):
        return {"ok": False, "error": "Mise à jour déjà en cours"}
    try:
        return _install(zf, files, version, min_exe)
    finally:
        _LOCK.release()


def _move(src, dst):
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    os.replace(src, dst)


NEW_LIST = "_nouveaux.json"


def _maj_rel(base):
    return os.path.relpath(paths.MAJ_FILE, base).replace("\\", "/")


def _placed_by_legacy(bak, base):
    tmp = os.path.join(base, "_maj_tmp")
    try:
        with open(os.path.join(tmp, "maj.json"), encoding="utf-8") as f:
            listed = json.load(f).get("files")
    except (OSError, ValueError, AttributeError):
        return []
    if not isinstance(listed, list):
        return []
    return [rel for rel in listed if isinstance(rel, str) and allowed_path(rel)
            and not any(os.path.lexists(os.path.join(root, *rel.split("/"))) for root in (bak, tmp))]


def _restore(bak, base):
    listed = os.path.join(bak, NEW_LIST)
    maj = os.path.join(bak, *_maj_rel(base).split("/"))
    try:
        with open(listed, encoding="utf-8") as f:
            created = json.load(f)
    except (OSError, ValueError):
        created = []
        if os.path.isfile(maj):
            created = _placed_by_legacy(bak, base)
            with open(listed, "w", encoding="utf-8") as f:
                json.dump(created, f)
                f.flush()
                os.fsync(f.fileno())
    for rel in created if isinstance(created, list) else []:
        if isinstance(rel, str) and allowed_path(rel):
            try:
                os.remove(os.path.join(base, *rel.split("/")))
            except FileNotFoundError:
                pass
    for root, _, names in os.walk(bak):
        for name in names:
            src = os.path.join(root, name)
            if src not in (listed, maj):
                _move(src, os.path.join(base, os.path.relpath(src, bak)))
    if os.path.isfile(maj):
        _move(maj, paths.MAJ_FILE)
    shutil.rmtree(bak)


def _drop(bak, base):
    last = [os.path.join(bak, *rel.split("/")) for rel in (_maj_rel(base), NEW_LIST)]
    for root, _, names in os.walk(bak):
        for name in names:
            path = os.path.join(root, name)
            if path not in last:
                os.remove(path)
    for path in last:
        try:
            os.remove(path)
        except FileNotFoundError:
            pass
    shutil.rmtree(bak)


def _installed(bak, base):
    if not os.path.isfile(paths.MAJ_FILE):
        return False
    return any(os.path.isfile(os.path.join(bak, *rel.split("/"))) for rel in (NEW_LIST, _maj_rel(base)))


def _resolve_backup(bak, base):
    marker = os.path.join(base, "_maj_valide")
    legacy = os.path.isdir(marker)
    if not os.path.isdir(bak):
        if legacy:
            os.rmdir(marker)
        return False
    if not legacy and not _installed(bak, base):
        _restore(bak, base)
        return True
    _drop(bak, base)
    if legacy:
        os.rmdir(marker)
    return False


def recover():
    if not paths.UPDATABLE or not _LOCK.acquire(blocking=False):
        return False
    try:
        base = paths.BASE_DIR
        bak = os.path.join(base, "_maj_bak")
        shutil.rmtree(bak + "_fini", ignore_errors=True)
        try:
            restored = _resolve_backup(bak, base)
        except OSError:
            return False
        shutil.rmtree(os.path.join(base, "_maj_tmp"), ignore_errors=True)
        return restored
    finally:
        _LOCK.release()


def _install(zf, files, version, min_exe):
    base = paths.BASE_DIR
    tmp, bak = os.path.join(base, "_maj_tmp"), os.path.join(base, "_maj_bak")
    maj_rel = _maj_rel(base)
    try:
        _resolve_backup(bak, base)
    except OSError:
        return {"ok": False, "error": "Écriture impossible dans le dossier de PKLab"}
    shutil.rmtree(tmp, ignore_errors=True)
    try:
        for rel in files:
            dst = os.path.join(tmp, *rel.split("/"))
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            with open(dst, "wb") as f:
                f.write(zf.read(rel))
                f.flush()
                os.fsync(f.fileno())
        with open(os.path.join(tmp, "maj.json"), "w", encoding="utf-8") as f:
            json.dump({"version": version, "min_exe": min_exe, "files": sorted(files)}, f, ensure_ascii=False, indent=1)
            f.flush()
            os.fsync(f.fileno())
        old = {}
        if os.path.isfile(paths.MAJ_FILE):
            try:
                with open(paths.MAJ_FILE, encoding="utf-8") as f:
                    old = json.load(f)
            except (OSError, ValueError):
                old = {}
        listed = old.get("files") if isinstance(old, dict) else None
        if not isinstance(listed, list):
            listed = []
        doomed = [rel for rel in listed if isinstance(rel, str) and rel not in files and allowed_path(rel)]
        created = sorted(rel for rel in files if not os.path.isfile(os.path.join(base, *rel.split("/"))))
        os.makedirs(bak)
        with open(os.path.join(bak, NEW_LIST), "w", encoding="utf-8") as f:
            json.dump(created, f)
            f.flush()
            os.fsync(f.fileno())
        for rel in [maj_rel, *doomed, *files]:
            src = os.path.join(base, *rel.split("/"))
            if os.path.isfile(src):
                _move(src, os.path.join(bak, *rel.split("/")))
        for rel in files:
            _move(os.path.join(tmp, *rel.split("/")), os.path.join(base, *rel.split("/")))
        _move(os.path.join(tmp, "maj.json"), paths.MAJ_FILE)
    except OSError:
        try:
            _resolve_backup(bak, base)
        except OSError:
            pass
        return {"ok": False, "error": "Écriture impossible dans le dossier de PKLab"}
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    try:
        _drop(bak, base)
    except OSError as error:
        logging.getLogger(__name__).warning("Suppression de _maj_bak impossible : %s", error)
    return {"ok": True, "version": version}


EXE_NAME = "PKLab.exe"
APPIMAGE_NAME = "PKLab-x86_64.AppImage"
MIN_EXE_SIZE = 20 * 1024 * 1024
MAX_EXE_SIZE = 400 * 1024 * 1024


def _self_file():
    import sys
    return paths.APPIMAGE or sys.executable


def apply_exe_update(url, digest):
    if not (paths.UPDATABLE or paths.APPIMAGE):
        return {"ok": False, "needPage": True, "error": "Mise à jour automatique impossible avec cette installation"}
    if not (digest or "").startswith("sha256:"):
        return {"ok": False, "needPage": True, "error": "Empreinte du nouvel exe absente"}
    exe = _self_file()
    magic = b"\x7fELF" if paths.APPIMAGE else b"MZ"
    new, old = exe + ".new", exe + ".old"
    h = hashlib.sha256()
    size = 0
    PROGRESS.update(done=0, total=0)
    try:
        req = urllib.request.Request(url, headers={"User-Agent": "PKLab", "Accept": "application/octet-stream"})
        with urllib.request.urlopen(req, timeout=60) as r, open(new, "wb") as f:
            try:
                PROGRESS["total"] = max(0, int(r.headers.get("Content-Length") or 0))
            except (AttributeError, TypeError, ValueError):
                PROGRESS["total"] = 0
            first = b""
            while True:
                chunk = r.read(1024 * 1024)
                if not chunk:
                    break
                if len(first) < len(magic):
                    first = (first + chunk)[:len(magic)]
                size += len(chunk)
                PROGRESS["done"] = size
                if size > MAX_EXE_SIZE:
                    raise ValueError("Fichier de mise à jour trop gros")
                h.update(chunk)
                f.write(chunk)
            f.flush()
            os.fsync(f.fileno())
    except PermissionError:
        _rm(new)
        return {"ok": False, "needPage": True, "error": "Écriture impossible dans le dossier de PKLab"}
    except Exception as e:
        _rm(new)
        return {"ok": False, "error": str(e) if isinstance(e, ValueError) else "Téléchargement impossible"}
    if h.hexdigest() != digest[7:].lower() or first != magic or size < MIN_EXE_SIZE:
        _rm(new)
        return {"ok": False, "error": "Fichier de mise à jour corrompu (empreinte différente)"}
    if paths.APPIMAGE:
        try:
            os.chmod(new, 0o755)
        except OSError:
            _rm(new)
            return {"ok": False, "needPage": True, "error": "Écriture impossible dans le dossier de PKLab"}
    _rm(old)
    try:
        os.replace(exe, old)
    except OSError:
        _rm(new)
        return {"ok": False, "needPage": True, "error": "Remplacement de PKLab.exe impossible"}
    try:
        os.replace(new, exe)
    except OSError:
        os.replace(old, exe)
        _rm(new)
        return {"ok": False, "needPage": True, "error": "Remplacement de PKLab.exe impossible"}
    return {"ok": True, "exe": True}


def _rm(p):
    try:
        os.remove(p)
    except OSError:
        pass


def cleanup_old_exe(wait_pid=None):
    import time
    if wait_pid:
        import osdep
        osdep.wait_pid(wait_pid)
    if not (paths.FROZEN or paths.APPIMAGE) or guard_active():
        return
    exe = _self_file()
    old = exe + ".old"
    for _ in range(20):
        if not os.path.exists(old):
            break
        _rm(old)
        time.sleep(0.25)
    _rm(exe + ".new")
    _rm(exe + ".bad")


GUARD_FILE, OK_FILE, REJECT_FILE = "maj_garde.json", "maj_ok", "maj_rejet.json"
GUARD_WAIT = 180
GUARD_STALE = 600


def _state(name):
    return os.path.join(paths.BASE_DIR, name)


def _read_json(path):
    try:
        with open(path, encoding="utf-8") as f:
            value = json.load(f)
    except (OSError, ValueError):
        return {}
    return value if isinstance(value, dict) else {}


def _write_json(path, value):
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(value, f)
        f.flush()
        os.fsync(f.fileno())
    os.replace(tmp, path)


def guard_active(now=None):
    import time
    t = _read_json(_state(GUARD_FILE)).get("t")
    return isinstance(t, (int, float)) and 0 <= (now if now is not None else time.time()) - t < GUARD_STALE


def rejected_version():
    v = _read_json(_state(REJECT_FILE)).get("version")
    return v if isinstance(v, str) else ""


def reject_version(version):
    try:
        _write_json(_state(REJECT_FILE), {"version": str(version)})
    except OSError:
        pass


def confirm_started(cleanup=True):
    if not guard_active():
        return False
    with open(_state(OK_FILE), "w", encoding="utf-8") as f:
        f.write("1")
    if cleanup:
        threading.Thread(target=_cleanup_after_guard, daemon=True).start()
    return True


def _cleanup_after_guard():
    import time
    for _ in range(60):
        if not os.path.exists(_state(GUARD_FILE)):
            break
        time.sleep(0.5)
    cleanup_old_exe()


def _kill_tree(proc):
    import subprocess
    import osdep
    if osdep.IS_WIN:
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(proc.pid)], capture_output=True, creationflags=0x08000000)
    else:
        osdep.stop_tree(proc)


def guard_command(version):
    return [_self_file() + ".old", "--update-guard", str(os.getpid()), str(version)], _launch_env()


def run_guard(parent_pid, version, popen=None, sleep=None, clock=None, kill=None, wait_pid=None):
    import subprocess
    import time
    import osdep
    popen, sleep, clock = popen or subprocess.Popen, sleep or time.sleep, clock or time.time
    kill, wait_pid = kill or _kill_tree, wait_pid or osdep.wait_pid
    old = _self_file()
    if not old.endswith(".old"):
        return
    exe = old[:-4]
    wait_pid(parent_pid)
    _write_json(_state(GUARD_FILE), {"t": time.time(), "version": version})
    _rm(_state(OK_FILE))
    env = _launch_env()

    def launch():
        return popen([exe], env=env, close_fds=True, creationflags=osdep.DETACHED, start_new_session=not osdep.IS_WIN)

    try:
        proc = launch()
    except OSError:
        proc = None
    ok, end = False, clock() + GUARD_WAIT
    while proc is not None and clock() < end:
        if os.path.exists(_state(OK_FILE)):
            ok = True
            break
        code = proc.poll()
        if code is not None:
            ok = code == 0
            break
        sleep(1)
    if not ok:
        if proc is not None:
            kill(proc)
        for _ in range(20):
            try:
                os.replace(exe, exe + ".bad")
                break
            except OSError:
                sleep(0.5)
        else:
            _rm(_state(GUARD_FILE))
            return
        os.replace(old, exe)
        _write_json(_state(REJECT_FILE), {"version": version})
        _rm(exe + ".bad")
        _rm(_state(GUARD_FILE))
        _rm(_state(OK_FILE))
        try:
            launch()
        except OSError:
            pass
        return
    _rm(_state(GUARD_FILE))
    _rm(_state(OK_FILE))


def _launch_env():
    drop = ("PKLAB_BASE_DIR", "PKLAB_RES_DIR", "APPIMAGE", "APPDIR", "ARGV0", "OWD") if paths.APPIMAGE else ("PKLAB_BASE_DIR",)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("_PYI", "_MEIPASS")) and k not in drop}
    if not paths.APPIMAGE:
        env["PYINSTALLER_RESET_ENVIRONMENT"] = "1"
    return env


def restart_command():
    import sys
    env = _launch_env()
    if paths.APPIMAGE:
        return [paths.APPIMAGE, "--wait-pid", str(os.getpid())], env
    return [sys.executable, "--wait-pid", str(os.getpid())], env
