import builtins
import json
import os
import sys
import time
from pathlib import Path

ORDER = json.loads(sys.argv[1])
FOLDER = Path(ORDER["folder"])
sys.frozen = True
sys._MEIPASS = str(FOLDER / "mei")
sys.executable = str(FOLDER / "PKLab.exe")
os.environ["LOCALAPPDATA"] = str(FOLDER / "local")
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "app"))

import update_banc
import paths

assert update_banc.DRIVER and Path(paths.BASE_DIR) == FOLDER / "local" / "PKLab" and paths.UPDATABLE
import updater

updater.MIN_EXE_SIZE = 1000


def stop_at(target):
    count = [0]

    def wrap(name, real):
        def inner(*args, **kwargs):
            if name == "open":
                mode = args[1] if len(args) > 1 else kwargs.get("mode", "r")
                if not str(args[0]).replace("\\", "/").startswith(FOLDER.as_posix()) or "r" in mode:
                    return real(*args, **kwargs)
            count[0] += 1
            if count[0] == target:
                print("ICI", name, *args[:2], flush=True)
                time.sleep(400)
            return real(*args, **kwargs)
        return inner
    for name in ("replace", "mkdir", "rmdir", "unlink", "remove", "fsync"):
        setattr(os, name, wrap(name, getattr(os, name)))
    builtins.open = wrap("open", open)


def main():
    if ORDER["op"] == "reprise":
        updater.recover()
        return paths.CURRENT_VERSION
    stop_at(ORDER["at"])
    if ORDER["op"] == "legere":
        return updater.apply_light_update(ORDER["url"], ORDER["digest"], "9.9.9")
    if ORDER["op"] == "garde":
        sys.executable += ".old"

        class Gone:
            pid = 0

            @staticmethod
            def poll():
                return 1
        updater.run_guard(0, "2.0.0", popen=lambda *a, **k: Gone, sleep=lambda s: None, kill=lambda p: None,
                          wait_pid=lambda p: None)
        return "ok"
    return updater.apply_exe_update(ORDER["url"], ORDER["digest"])


print("FIN", json.dumps(main()), flush=True)
