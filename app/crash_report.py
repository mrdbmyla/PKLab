import getpass
import json
from pathlib import Path
import re
import sys
import threading
import time
import traceback

from save_editor import atomic_write
from social_crash import CONTROL, redact, signature


def prepare(kind, message, stack, version, platform, home, username, base, secrets=()):
    def clean(text):
        text = text.replace("\r\n", "\n").replace("\r", "\n").replace("\\", "/")
        for value, marker in ((base, "<path>"), (home, "<home>")):
            path = str(value).replace("\\", "/").rstrip("/")
            if path:
                text = re.sub(re.escape(path), marker, text, flags=re.I)
        text = redact(text)
        for name in (username, *secrets):
            if name:
                text = re.sub(re.escape(name), "<user>", text, flags=re.I)
        return CONTROL.sub(" ", text)

    message = " ".join(clean(message).split())[:300] or kind
    stack = clean(stack)[:4000]
    return {"kind": kind, "version": version, "platform": platform, "message": message,
            "stack": stack, "signature": signature(kind, message, stack)}


class Reporter:
    def __init__(self, base, client, version):
        self.path = Path(base) / "crash-setting.json"
        self.client = client
        self.version = version
        self.lock = threading.Lock()
        self.busy = threading.Lock()
        self.seen = set()
        self.next_send = 0
        try:
            data = json.loads(self.path.read_text(encoding="utf-8"))
            self.enabled = isinstance(data, dict) and data.get("enabled") is True
        except (OSError, ValueError, RecursionError):
            self.enabled = False

    def set_enabled(self, value):
        if type(value) is not bool:
            raise ValueError("invalid")
        with self.lock:
            atomic_write(self.path, json.dumps({"enabled": value}).encode("utf-8"))
            self.enabled = value

    def submit(self, kind, message, stack):
        if (not self.enabled or time.monotonic() < self.next_send or len(self.seen) >= 10
                or not self.busy.acquire(blocking=False)):
            return None
        try:
            worker = threading.Thread(target=self._send, args=(kind, message, stack), daemon=True)
            worker.start()
            return worker
        except Exception:
            self.busy.release()
            return None

    def _send(self, kind, message, stack):
        try:
            cfg = self.client.crash_profile()
            if not cfg:
                return
            payload = prepare(kind, message, stack, self.version(), "windows" if sys.platform == "win32" else "linux",
                              Path.home(), getpass.getuser(), self.path.parent, (cfg["token"], cfg.get("nickname")))
            with self.lock:
                now = time.monotonic()
                if not self.enabled or now < self.next_send or len(self.seen) >= 10 or payload["signature"] in self.seen:
                    return
                self.seen.add(payload["signature"])
                self.next_send = now + 10
            self.client.send(cfg, "crash_report", **payload)
        except Exception:
            pass
        finally:
            self.busy.release()

    def install(self):
        previous, previous_thread = sys.excepthook, threading.excepthook

        def capture(kind, value, tb):
            try:
                if self.enabled and issubclass(kind, Exception):
                    stack = "\n".join(f"{frame.f_code.co_name}:{line}" for frame, line in traceback.walk_tb(tb))
                    self.submit("python", f"{kind.__name__}: {value}", stack)
            except Exception:
                pass

        def main_hook(kind, value, tb):
            capture(kind, value, tb)
            previous(kind, value, tb)

        def thread_hook(args):
            capture(args.exc_type, args.exc_value, args.exc_traceback)
            previous_thread(args)

        sys.excepthook = main_hook
        threading.excepthook = thread_hook
