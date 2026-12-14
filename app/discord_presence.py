import ctypes
import json
import os
import select
import socket
import struct
import threading
import time
import uuid

APP_ID = "1581768379394564228"
ACTIVITY = {
    "type": 0,
    "details": "Multi-tools Pokémon",
    "state": "www.pklab.fr",
    "buttons": [{"label": "Visitez le site", "url": "https://www.pklab.fr/"}],
    "assets": {"large_image": "pklab", "large_text": "PKLab"},
}
HEADER = struct.Struct("<II")
IS_WIN = os.name == "nt"

if IS_WIN:
    import msvcrt
    from ctypes import wintypes

    _peek = ctypes.WinDLL("kernel32", use_last_error=True).PeekNamedPipe
    _peek.argtypes = (
        wintypes.HANDLE,
        wintypes.LPVOID,
        wintypes.DWORD,
        wintypes.LPDWORD,
        wintypes.LPDWORD,
        wintypes.LPDWORD,
    )
    _peek.restype = wintypes.BOOL


def _ipc_paths():
    if IS_WIN:
        for index in range(10):
            yield rf"\\.\pipe\discord-ipc-{index}"
        return

    roots = [os.environ.get(name) for name in ("XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP")]
    runtime = os.environ.get("XDG_RUNTIME_DIR")
    if runtime:
        roots.append(os.path.join(runtime, "app", "com.discordapp.Discord"))
    for root in dict.fromkeys(roots + ["/tmp"]):
        if root:
            for index in range(10):
                yield os.path.join(root, f"discord-ipc-{index}")


def _connect():
    for path in _ipc_paths():
        try:
            if IS_WIN:
                return open(path, "r+b", buffering=0)
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as client:
                client.settimeout(0.25)
                client.connect(path)
                client.settimeout(None)
                return client.makefile("rwb", buffering=0)
        except OSError:
            continue
    return None


def _read_exact(channel, size, stopped, deadline):
    data = bytearray()
    while len(data) < size:
        if stopped.is_set() or (deadline is not None and time.monotonic() >= deadline):
            raise EOFError
        remaining = size - len(data)
        if IS_WIN:
            available = wintypes.DWORD()
            handle = msvcrt.get_osfhandle(channel.fileno())
            if not _peek(handle, None, 0, None, ctypes.byref(available), None):
                raise ctypes.WinError(ctypes.get_last_error())
            if not available.value:
                stopped.wait(0.2)
                continue
            remaining = min(remaining, available.value)
        elif not select.select([channel], [], [], 0.2)[0]:
            continue

        chunk = channel.read(remaining)
        if not chunk:
            raise EOFError
        data.extend(chunk)
    return bytes(data)


def _send(channel, opcode, payload):
    if not isinstance(payload, bytes):
        payload = json.dumps(payload, separators=(",", ":")).encode("utf-8")
    packet = memoryview(HEADER.pack(opcode, len(payload)) + payload)
    while packet:
        written = channel.write(packet)
        if not written:
            raise EOFError
        packet = packet[written:]


def _receive(channel, stopped, deadline=None):
    while True:
        opcode, size = HEADER.unpack(_read_exact(channel, HEADER.size, stopped, deadline))
        if size > 1_048_576 or opcode == 2:
            raise EOFError
        data = _read_exact(channel, size, stopped, deadline)
        if opcode == 3:
            _send(channel, 4, data)
        elif opcode == 1:
            message = json.loads(data)
            if not isinstance(message, dict) or message.get("evt") == "ERROR":
                raise EOFError
            return message


def _set_activity(channel, activity):
    _send(channel, 1, {
        "cmd": "SET_ACTIVITY",
        "args": {"pid": os.getpid(), "activity": activity},
        "nonce": uuid.uuid4().hex,
    })


def _run(stopped):
    while not stopped.is_set():
        try:
            channel = _connect()
            if channel is not None:
                with channel:
                    _send(channel, 0, {"v": 1, "client_id": APP_ID})
                    deadline = time.monotonic() + 5
                    while _receive(channel, stopped, deadline).get("evt") != "READY":
                        pass
                    if stopped.is_set():
                        return
                    _set_activity(channel, ACTIVITY)
                    try:
                        while not stopped.is_set():
                            _receive(channel, stopped)
                    finally:
                        if stopped.is_set():
                            _set_activity(channel, None)
        except (OSError, EOFError, ValueError):
            pass
        stopped.wait(8)


def start():
    stopped = threading.Event()
    worker = threading.Thread(target=_run, args=(stopped,), daemon=True, name="Discord Presence")
    worker.start()

    def stop():
        stopped.set()
        worker.join(timeout=0.4)

    return stop
