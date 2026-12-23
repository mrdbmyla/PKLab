import http.client
import sys
import threading
import unittest
from http.server import ThreadingHTTPServer
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import app
import i18n
from pokedata import NATURES


class Report(unittest.TestCase):
    def test_every_nature_is_translated_inside_a_report_line(self):
        for lang in ("en", "es"):
            exact = i18n._load(lang)["exact"]
            for name in NATURES.values():
                with self.subTest(lang=lang, nature=name):
                    self.assertEqual(i18n.tr(f"(IV 16, {name}, #1)", lang), f"(IV 16, {exact[name]}, #1)")


class Listing(unittest.TestCase):
    def test_folders_are_never_listed(self):
        server = ThreadingHTTPServer(("127.0.0.1", 0), app.Handler)
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        port = server.server_address[1]
        with patch.object(app, "PORT", port), patch.object(app.Handler, "log_message"):
            for method in ("GET", "HEAD"):
                for path, status in (("/", 404), ("/data/", 404), ("/pklab.html", 200)):
                    with self.subTest(method=method, path=path):
                        c = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
                        c.request(method, path)
                        r = c.getresponse()
                        r.read()
                        c.close()
                        self.assertEqual(r.status, status)


if __name__ == "__main__":
    unittest.main()
