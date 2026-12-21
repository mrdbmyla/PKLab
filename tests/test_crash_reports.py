import ast
from contextlib import closing
from email.message import Message
from io import BytesIO
import json
from pathlib import Path
import sys
import tempfile
import threading
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import crash_report
from social_client import SocialClient
from social_relay import RelayHandler, SocialError, SocialStore


def report(message="broken", stack="first\nsecond\nthird"):
    return crash_report.prepare("js", message, stack, "1.2.3", "windows",
                                r"C:\Users\Alice", "Alice", r"D:\My Games\PKLab")


class CrashClientTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.client = SocialClient()
        self.client.path = self.root / "profile.json"
        self.client.send = Mock()
        self.r = crash_report.Reporter(self.root, self.client, lambda: "1.2.3")

    def profile(self):
        self.client.save({"registered": True, "token": "a" * 43, "relay": "https://example.org", "nickname": "PlayerTest"})

    def submit(self, message):
        worker = self.r.submit("js", message, "frame")
        if worker:
            worker.join(2)
            self.assertFalse(worker.is_alive())

    def test_scrub_and_lengths(self):
        value = report(r"ALICE C:\Users\Alice\private.txt alice@example.org 192.0.2.3:4321",
                       'File "D:\\My Games\\PKLab\\hidden.py", line 7\n/var/lib/test path/secret.txt\n'
                       'at [2001:db8::1]:80 ::1\n\\\\server\\share\\secret\nBearer ' + "x" * 43)
        text = (value["message"] + value["stack"]).lower()
        for secret in ("alice", "private", "example.org", "192.0", "db8", "::1", "my games", "hidden",
                       "var/lib", "secret", "server", "x" * 43):
            self.assertNotIn(secret, text)
        self.assertIn("<home>", text)
        self.assertIn("<path>", text)
        value = report("!" * 350, "?" * 4200)
        self.assertEqual((len(value["message"]), len(value["stack"])), (300, 4000))

    def test_signature(self):
        self.assertEqual(report("bug1", "a\nb2\nc\nd")["signature"], report("bug9", "x\nb3\nc\nd")["signature"])
        self.assertNotEqual(report("bug")["signature"], report("other")["signature"])
        self.assertRegex(report()["signature"], r"^[a-f0-9]{64}$")

    def test_independent_sensitive_values(self):
        self.assertNotIn(".0.2.1", report("::ffff:192.0.2.1")["message"])
        for value in ("mail+tag@example.net", "192.168.10.22", "fe80::abcd:1234", "::ffff:192.0.2.1",
                      "alice", "/opt/Private Folder/user.txt", r"E:\Private Folder\user.txt"):
            with self.subTest(value=value):
                result = report(value, value)
                self.assertNotIn(value, result["message"])
                self.assertNotIn(value, result["stack"])

    def test_local_routes(self):
        source = (Path(__file__).resolve().parents[1] / "app" / "app.py").read_bytes()
        handler = next(c for c in ast.parse(source).body if isinstance(c, ast.ClassDef) and c.name == "Handler")
        methods = [f for f in handler.body if isinstance(f, ast.FunctionDef) and f.name in ("_get", "_post", "_read_json_body")]
        ns = {"CRASHES": self.r, "json": json}
        exec(compile(ast.Module(body=methods, type_ignores=[]), "app.py", "exec"), ns)
        obj = SimpleNamespace(path="/api/crash-setting", _send_json=Mock(), send_error=Mock())
        obj._read_json_body = lambda: ns["_read_json_body"](obj)

        def post(data):
            body = json.dumps(data).encode()
            obj.headers = Message()
            obj.headers["Content-Type"] = "application/json"
            obj.headers["Content-Length"] = str(len(body))
            obj.rfile = BytesIO(body)
            ns["_post"](obj)

        ns["_get"](obj)
        obj._send_json.assert_called_with({"ok": True, "enabled": False})
        post({"enabled": "false"})
        obj._send_json.assert_called_with({"ok": False, "enabled": False})
        post({"enabled": True})
        ns["_get"](obj)
        obj._send_json.assert_called_with({"ok": True, "enabled": True})
        obj.path = "/api/crash"
        with patch.object(self.r, "submit") as submit:
            post({"kind": "python", "message": "fake", "stack": ""})
            submit.assert_not_called()
            post({"kind": "js", "message": "broken", "stack": "frames"})
            submit.assert_called_once_with("js", "broken", "frames")

    def test_consent_and_registration(self):
        self.assertFalse(self.r.enabled)
        self.submit("off")
        self.r.set_enabled(True)
        self.assertTrue(crash_report.Reporter(self.root, self.client, str).enabled)
        self.submit("no profile")
        self.client.save({"registered": False, "token": "a" * 43})
        self.submit("unregistered")
        self.profile()
        self.r.set_enabled(False)
        self.submit("disabled")
        self.client.send.assert_not_called()
        self.assertFalse(crash_report.Reporter(self.root, self.client, str).enabled)
        with self.assertRaises(ValueError):
            self.r.set_enabled(1)

    def test_atomic_failure_and_corruption(self):
        with patch("os.replace", side_effect=OSError("disk")):
            with self.assertRaises(OSError):
                self.r.set_enabled(True)
        self.assertFalse(self.r.enabled)
        self.assertEqual(list(self.root.iterdir()), [])
        self.r.path.write_text('{"enabled": "true"}', encoding="utf-8")
        self.assertFalse(crash_report.Reporter(self.root, self.client, str).enabled)

    def test_session_limits(self):
        self.profile()
        self.r.set_enabled(True)
        with patch("crash_report.time.monotonic", return_value=0) as clock:
            self.submit("first1")
            clock.return_value = 9
            self.submit("early")
            clock.return_value = 10
            self.submit("first2")
            self.assertEqual(self.client.send.call_count, 1)
            for i, letter in enumerate("abcdefghijk", 1):
                clock.return_value = 10 * i
                self.submit(letter)
        self.assertEqual(self.client.send.call_count, 10)
        self.assertEqual(self.client.send.call_args.args[1], "crash_report")

    def test_background_failure_and_profile_scrubbing(self):
        self.profile()
        self.r.set_enabled(True)
        started, release = threading.Event(), threading.Event()

        def send(*args, **kwargs):
            started.set()
            release.wait(2)
            raise OSError("offline")

        self.client.send.side_effect = send
        worker = self.r.submit("js", "PlayerTest " + "a" * 43, "trace")
        self.assertTrue(started.wait(1))
        self.assertTrue(worker.is_alive())
        release.set()
        worker.join(2)
        payload = json.dumps(self.client.send.call_args.kwargs)
        self.assertNotIn("PlayerTest", payload)
        self.assertNotIn("a" * 43, payload)

    def test_hooks_chain(self):
        with patch.object(sys, "excepthook") as old, patch.object(threading, "excepthook") as thread_old, \
                patch.object(self.r, "submit") as submit:
            self.r.set_enabled(True)
            self.r.install()
            error = RuntimeError("oops")
            sys.excepthook(RuntimeError, error, None)
            args = SimpleNamespace(exc_type=RuntimeError, exc_value=error, exc_traceback=None)
            threading.excepthook(args)
            old.assert_called_once_with(RuntimeError, error, None)
            thread_old.assert_called_once_with(args)
            self.assertEqual(submit.call_count, 2)
            self.assertEqual(submit.call_args.args[0], "python")


class CrashRelayTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.store = SocialStore(str(Path(tmp.name) / "relay.db"))
        self.a, self.b = "a" * 43, "b" * 43
        for token in (self.a, self.b):
            self.store.request(token, "register", {"nickname": token[0] * 4})

    def send(self, token, **changes):
        return self.store.request(token, "crash_report", {**report(), **changes})

    def query(self, sql):
        with closing(self.store.connect()) as db:
            return tuple(db.execute(sql).fetchone())

    def test_strict_validation_and_auth(self):
        with self.assertRaisesRegex(SocialError, "identity"):
            self.send("c" * 43)
        for key, bad in [("kind", []), ("kind", "other"), ("message", 1), ("message", "  "),
                         ("message", "m" * 301), ("stack", "s" * 4001), ("stack", None),
                         ("version", "1..2"), ("version", True), ("platform", {}), ("platform", "osx"),
                         ("signature", "z" * 64), ("signature", "0" * 63), ("message", "\x1b[2J"),
                         ("stack", "\ud800"), ("address", "192.0.2.1")]:
            with self.subTest(key=key), self.assertRaisesRegex(SocialError, "invalid"):
                self.send(self.a, **{key: bad})
        self.assertEqual(self.query("SELECT COUNT(*) FROM crashes"), (0,))

    def test_counts_dates_and_cascade(self):
        with patch("social_crash.time.time", side_effect=[1000, 1001, 1002]):
            self.send(self.a)
            self.send(self.a)
            self.send(self.b)
        self.assertEqual(self.query("SELECT count, first_at, last_at FROM crashes"), (3, 1000, 1002))
        self.assertEqual(self.query("SELECT COUNT(*) FROM crash_seen"), (2,))
        self.store.request(self.a, "delete_account", {})
        self.assertEqual(self.query("SELECT COUNT(*) FROM crash_seen"), (1,))

    def test_http_unicode_budget_is_specific_to_crashes(self):
        for action, expected in (("crash_report", 200), ("sync", 400)):
            body = json.dumps({**report("🧪" * 300, "🧪" * 4000), "action": action}).encode()
            headers = Message()
            headers["Content-Length"] = str(len(body))
            headers["Content-Type"] = "application/json"
            headers["Authorization"] = "Bearer " + self.a
            handler = SimpleNamespace(path="/v1/social", headers=headers, rfile=BytesIO(body), wfile=BytesIO(),
                                      client_address=("127.0.0.1", 1), server=SimpleNamespace(store=self.store),
                                      send_response=Mock(), send_header=Mock(), end_headers=Mock())
            RelayHandler.do_POST(handler)
            handler.send_response.assert_called_once_with(expected)
        self.assertEqual(self.query("SELECT count FROM crashes"), (1,))

    def test_rolling_limit_including_repeats(self):
        with patch("social_crash.time.time", return_value=100000) as clock:
            self.send(self.a)
            clock.return_value += 42
            for _ in range(19):
                self.send(self.a)
            with self.assertRaisesRegex(SocialError, "slow_down"):
                self.send(self.a, **report("distinct"))
            self.send(self.b)
            clock.return_value = 100000 + 86400
            self.send(self.a)
            with self.assertRaisesRegex(SocialError, "slow_down"):
                self.send(self.a)

    def test_old_player_expires_even_if_signature_is_active(self):
        with patch("social_crash.time.time", return_value=100000) as clock:
            self.send(self.a)
            clock.return_value += 86400
            self.send(self.b)
            clock.return_value += 29 * 86400
            self.send(self.b)
        self.assertEqual(self.query("SELECT COUNT(*) FROM crash_seen"), (1,))
        self.assertEqual(self.query("SELECT count FROM crashes"), (3,))

    def test_cap_and_retention(self):
        with closing(self.store.connect()) as db, db:
            db.executemany("INSERT INTO crashes(signature,kind,message,stack,version,platform,count,first_at,last_at) "
                           "VALUES(?, 'js','old','','1.0','linux',1,?,?)",
                           ((f"{i:064x}", i, i) for i in range(5000)))
        with patch("social_crash.time.time", return_value=6000):
            self.send(self.a)
        self.assertEqual(self.query("SELECT COUNT(*), MIN(last_at) FROM crashes"), (5000, 1))
        with patch("social_crash.time.time", return_value=6001 + 30 * 86400):
            self.send(self.b)
        self.assertEqual(self.query("SELECT COUNT(*), MAX(count) FROM crashes"), (1, 1))
        self.assertEqual(self.query("SELECT COUNT(*) FROM crash_seen"), (1,))
