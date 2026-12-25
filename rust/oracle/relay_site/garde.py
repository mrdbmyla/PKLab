import asyncio
import ipaddress
import os
import socket
import sys
from urllib.parse import urlsplit

for name in [name for name in os.environ if name.lower().endswith("_proxy")]:
    del os.environ[name]
os.environ.update(HTTP_PROXY="http://127.0.0.1:9", HTTPS_PROXY="http://127.0.0.1:9", NO_PROXY="localhost,127.0.0.1")


class Outside(OSError):
    pass


def local(host):
    if isinstance(host, (bytes, bytearray)):
        host = host.decode("latin-1")
    if host in (None, "", "localhost"):
        return True
    try:
        return ipaddress.ip_address(host.split("%")[0]).is_loopback
    except ValueError:
        return False


def own(host):
    try:
        address = ipaddress.ip_address(host)
        if address.is_unspecified or address.is_multicast:
            return False
        with socket.socket(socket.AF_INET if address.version == 4 else socket.AF_INET6, socket.SOCK_DGRAM) as link:
            link.bind((host, 0))
        return True
    except (OSError, TypeError, ValueError):
        return False


def check(address):
    if isinstance(address, tuple) and not local(address[0]) and not own(address[0]):
        raise Outside(f"adresse hors de la machine interdite : {address}")


def relay(value):
    host = urlsplit(value).hostname if value.strip() else None
    if value == "" or not (local(host) or host.endswith(".invalid")):
        raise Outside(f"relais interdit dans un banc : {value!r}")


def watch(event, args):
    if event in ("socket.connect", "socket.sendto", "socket.sendmsg"):
        check(args[1])
    elif event in ("socket.getaddrinfo", "socket.gethostbyname"):
        if not local(args[0]) and args[0] != socket.gethostname():
            raise Outside(f"nom hors de la machine interdit : {args[0]}")


sys.addaudithook(watch)
if sys.platform == "win32":
    from asyncio import windows_events

    class Proactor(windows_events.IocpProactor):
        def connect(self, conn, address):
            check(address)
            return super().connect(conn, address)

        def sendto(self, conn, buf, flags=0, addr=None):
            check(addr)
            return super().sendto(conn, buf, flags, addr)

    windows_events.IocpProactor = Proactor
assert asyncio
