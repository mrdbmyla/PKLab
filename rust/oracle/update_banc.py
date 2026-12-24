import ast
import hashlib
import io
import json
import os
import socket
import subprocess
import sys
import threading
import urllib.request
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[2]
APP = ROOT / "app"
WORK = ROOT / "_3dstest" / "rust_proto" / "update"
DEBUG = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "_3dstest" / "rust_target" / "update")) / "debug"
DRIVER = DEBUG / "examples" / "update_essai.exe"
TOOL = DEBUG / "pklab-livraison.exe"
REPO = "mrdbmyla/PKLab"
sys.path.insert(0, str(APP))
os.environ["NO_PROXY"] = "127.0.0.1"


class Outside(RuntimeError):
    pass


def local(address):
    if isinstance(address, tuple) and address[0] not in ("127.0.0.1", "::1", "localhost"):
        raise Outside(f"adresse extérieure refusée : {address[0]}")


def close_network():
    connect, connect_ex, lookup, sendto = (socket.socket.connect, socket.socket.connect_ex,
                                           socket.getaddrinfo, socket.socket.sendto)

    def guarded(real):
        def call(self, address, *rest):
            local(address)
            return real(self, address, *rest)
        return call

    def guarded_sendto(self, data, *rest):
        local(rest[-1])
        return sendto(self, data, *rest)

    def guarded_lookup(host, *rest, **named):
        local((host,))
        return lookup(host, *rest, **named)

    socket.socket.connect = guarded(connect)
    socket.socket.connect_ex = guarded(connect_ex)
    socket.socket.sendto = guarded_sendto
    socket.getaddrinfo = guarded_lookup


close_network()


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def build_zip(files, version="9.9.9", min_exe="0.0.1", manifest=None, extra=None, method=zipfile.ZIP_DEFLATED):
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", method) as zf:
        for rel, data in files.items():
            zf.writestr(rel, data)
        for info, data in extra or []:
            zf.writestr(info, data)
        listed = {rel: hashlib.sha256(data).hexdigest() for rel, data in files.items()}
        made = {"version": version, "min_exe": min_exe, "files": listed}
        zf.writestr("manifest.json", json.dumps(made if manifest is None else manifest(made)))
    return out.getvalue()


class Server:
    def __init__(self):
        routes = self.routes = {}
        self.seen = []
        seen = self.seen

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *_):
                pass

            def do_GET(self):
                seen.append((self.path, self.headers.get("User-Agent"), self.headers.get("Accept")))
                answer = routes.get(self.path)
                self.close_connection = True
                if answer is None:
                    answer = (404, {}, b"")
                if callable(answer):
                    answer = answer(self)
                    if answer is None:
                        return
                status, headers, body = answer
                self.send_response(status)
                for name, value in {"Content-Length": str(len(body)), "Connection": "close", **headers}.items():
                    if value is not None:
                        self.send_header(name, value)
                self.end_headers()
                try:
                    self.wfile.write(body)
                except OSError:
                    pass

        self.http = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.http.daemon_threads = True
        self.port = self.http.server_address[1]
        assert self.port != 8731
        self.url = f"http://127.0.0.1:{self.port}"
        threading.Thread(target=self.http.serve_forever, daemon=True).start()

    def put(self, path, body, status=200, **headers):
        self.routes[path] = (status, {name.replace("_", "-"): value for name, value in headers.items()}, body)
        return self.url + path

    def release(self, prefix, version, assets, body="- Better", site=None, **more):
        site = site or f"{self.url}{prefix}/site"
        listed = []
        for name, data in assets.items():
            path = f"/{REPO}/releases/download/v{version}/{name}"
            self.put(f"{prefix}/site{path}", data)
            listed.append({"name": name, "browser_download_url": site + path, "digest": digest(data)})
        answer = {"tag_name": f"v{version}", "body": body, "html_url": f"{site}/{REPO}/releases/tag/v{version}",
                  "assets": listed, **more}
        self.put(f"{prefix}/api/repos/{REPO}/releases/latest", json.dumps(answer).encode())
        return answer


def reroute(prefix_url):
    real = urllib.request.urlopen

    def opened(request, *args, **kwargs):
        url = request.full_url
        for public, name in (("https://api.github.com", "/api"), ("https://github.com", "/site")):
            if url.startswith(public):
                request = urllib.request.Request(prefix_url + name + url[len(public):], headers=dict(request.header_items()))
        local((urlsplit(request.full_url).hostname,))
        return real(request, *args, **kwargs)
    return opened


class Pilot:
    def __init__(self):
        self.proc = subprocess.Popen([str(DRIVER)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8")

    def ask(self, **order):
        self.proc.stdin.write(json.dumps(order) + "\n")
        self.proc.stdin.flush()
        return self.proc.stdout.readline()

    def __call__(self, **order):
        line = self.ask(**order)
        assert line, (order, self.proc.wait())
        return json.loads(line)

    def close(self):
        self.proc.stdin.close()
        self.proc.stdout.close()
        self.proc.wait()

    def kill(self):
        self.proc.kill()
        self.proc.stdin.close()
        self.proc.stdout.close()
        self.proc.wait()


def tree(folder):
    out = {}
    for path in sorted(Path(folder).rglob("*")):
        rel = path.relative_to(folder).as_posix()
        out[rel + ("/" if path.is_dir() else "")] = "" if path.is_dir() else path.read_bytes()
    return out


def app_functions(*names, **space):
    source = (APP / "app.py").read_bytes()
    nodes = [n for n in ast.parse(source).body if isinstance(n, ast.FunctionDef) and n.name in names]
    assert len(nodes) == len(names)
    exec(compile(ast.Module(body=nodes, type_ignores=[]), "app.py", "exec"), space)
    return space
