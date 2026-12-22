import ctypes
import hashlib
import os
import re
import shutil
import socket
import struct
import time

import azahar_reader
import shiny4

LISTEN_RVA = 0x1242982
LISTEN_CODE = bytes.fromhex("66b9a3b3ff157470cd00488d4e286689842492000000c784249400000000000000")
PORT_AT, HOST_AT = 2, 29
LOOPBACK = b"\x7f\x00\x00\x01"
DISK_MARGIN = 1 << 30
WINDOW_RAM = 1450 << 20
RNG_STATE = 624 * 4
RNG = {"POKEMON X": (0x08C5284C, 0x08C52848, 0x08C52808), "POKEMON OR": (0x08C59E48, 0x08C59E44, 0x08C59E04),
       "POKEMON S": (0x33195B7C, 0x3319653C, None), "POKEMON US": (0x330D35CC, 0x330D3F8C, None)}
for _twin, _key in (("POKEMON X", "POKEMON Y"), ("POKEMON OR", "POKEMON AS"), ("POKEMON S", "POKEMON M"),
                    ("POKEMON US", "POKEMON UM")):
    RNG[_key] = RNG[_twin]
BUTTONS = {"a": ("A", 65), "b": ("B", 83), "x": ("X", 90), "y": ("Y", 88), "l": ("L", 81), "r": ("R", 87),
           "start": ("Start", 77), "select": ("Select", 78), "zl": ("ZL", 49), "zr": ("ZR", 50),
           "up": ("DUp", 84), "down": ("DDown", 71), "left": ("DLeft", 70), "right": ("DRight", 72)}
CIRCLE = {"up": ("Up", 0x01000013), "down": ("Down", 0x01000015), "left": ("Left", 0x01000012), "right": ("Right", 0x01000014)}
PROFILE_INI = (("[Data%20Storage]", "use_custom_storage", "false"), ("[Debugging]", "enable_rpc_server", "true"),
               ("[Debugging]", "instant_debug_log", "true"), ("[Renderer]", "frame_limit", "100"), ("[UI]", "saveStateWarning", "false"), ("[UI]", "firstStart", "false"),
               ("[UI]", "pauseWhenInBackground", "false"), ("[UI]", "muteWhenInBackground", "false"),
               ("[UI]", "enable_discord_presence", "false"), ("[UI]", "singleWindowMode", "true"))
LAYOUT_KEYS = ("layout_option", "large_screen_proportion", "small_screen_position", "layouts_to_cycle")
SWAP_KEY = "Shortcuts\\Main%20Window\\Toggle%20Screen%20Layout\\KeySeq"
HOST_RAM = 0x10001000
READERS = {}
_KNOWN = {}


def known(exe, sha256):
    try:
        info = os.stat(exe)
        key = exe, info.st_size, info.st_mtime_ns
        if _KNOWN.get("key") != key:
            with open(exe, "rb") as f:
                _KNOWN.update(key=key, sha256=hashlib.file_digest(f, "sha256").hexdigest())
        return _KNOWN["sha256"] == sha256
    except OSError:
        return False


def _ini_values(lines):
    section, values = "", {}
    for line in lines:
        text = line.strip()
        if text.startswith("["):
            section = text
        elif "=" in text:
            name, value = text.split("=", 1)
            values[section, name.strip()] = value.strip().strip('"')
    return values


def custom_storage(home):
    values = _ini_values(shiny4._read_lines(os.path.join(home, "user", "config", "qt-config.ini")))
    return values.get(("[Data%20Storage]", "use_custom_storage"), "false").lower() == "true"


def keyboard_map(lines):
    values = _ini_values(lines)
    profile = values.get(("[Controls]", "profile"), "0")
    prefix = f"profiles\\{int(profile) + 1 if profile.isdigit() else 1}\\"
    keys = {}

    def bind(name, code):
        vk = shiny4._qt_to_vk(code)
        if vk:
            keys[name] = vk

    for button, (name, code) in BUTTONS.items():
        value = values.get(("[Controls]", prefix + "button_" + button))
        found = re.search(r"\bcode:(\d+)", value or "")
        if value is None:
            bind(name, code)
        elif "engine:keyboard" in value and found:
            bind(name, int(found[1]))
    circle = values.get(("[Controls]", prefix + "circle_pad"))
    for side, (name, code) in CIRCLE.items():
        part = re.search(rf"(?:^|,){side}:([^,]*)", circle or "")
        found = re.search(r"code\$0(\d+)", part[1]) if part else None
        if circle is None:
            bind(name, code)
        elif found and "engine$0keyboard" in part[1]:
            bind(name, int(found[1]))
    return keys


def _layout(ini, custom, height):
    values = _ini_values(ini)
    for (section, key), value in _ini_values(custom).items():
        if section == "[Layout]" and _ini_values(custom).get((section, key + "\\use_global")) == "false":
            values[section, key] = value

    def number(key, default):
        try:
            return float(values.get(("[Layout]", key), default))
        except ValueError:
            return float(default)

    own = int(number("layout_option", 0))
    if own == 1:
        return (400, 240), (), False
    if own == 2:
        part, side = max(number("large_screen_proportion", 4), 1), int(number("small_screen_position", 2))
        size = (400, 240 + 240 / part) if side in (6, 7) else (400 + 320 / part, 240)
        return tuple(round(x) for x in size), (), False
    part = next((p for p in (2, 3) if 240 + 240 // p <= height), 4)
    rows = zip(LAYOUT_KEYS, ("2", str(part), "7", f"2, {0 if own == 4 else own}"))
    return (400, 240 + 240 // part), tuple(("[Layout]", k, v) for k, v in rows), True


def _mode(rel, tid):
    parts = rel.lower().split("/")
    title = f"{tid:016x}"
    if parts[-1].endswith(".part") or ".avant_shiny4" in parts[-1]:
        return None
    for part in parts:
        other = re.match(r"([0-9a-f]{16})(?![0-9a-f])", part)
        if other and other[1] != title:
            return None
    if parts[0] == "sdmc":
        inside = parts[4:]
        if len(parts) < 6 or parts[1] != "nintendo 3ds":
            return None
        if inside[0] == "title":
            if len(inside) < 4 or inside[2] != title[8:]:
                return None
            return "link" if "content" in inside else "copy"
        return "copy" if inside[0] in ("extdata", "dbs") else None
    if parts[0] == "nand":
        return "link" if "content" in parts else "copy"
    if parts[0] == "load":
        return "link"
    return "copy" if parts[0] in ("config", "sysdata", "shaders", "cheats") else None


def files(home, tid):
    user, found = os.path.join(home, "user"), []
    for folder, _, names in os.walk(user):
        for name in names:
            path = os.path.join(folder, name)
            rel = os.path.relpath(path, user).replace("\\", "/")
            mode = _mode(rel, tid)
            if mode:
                found.append((rel, mode, os.path.getsize(path)))
    return found


def shortage(root, home, tid, state_size, running=0):
    size = sum(n for _, mode, n in files(home, tid) if mode == "copy") + state_size
    need = shiny4.N * size + DISK_MARGIN
    free = shutil.disk_usage(root).free
    if free < need:
        return f"Pas assez d'espace disque pour le ×4 : {need / 2**30:.1f} Go nécessaires, {free / 2**30:.1f} Go libres"
    free = free_ram() + running
    if free < shiny4.N * WINDOW_RAM:
        return f"Pas assez de mémoire pour le ×4 : {shiny4.N * WINDOW_RAM / 2**30:.1f} Go nécessaires, {free / 2**30:.1f} Go libres"
    return None


def free_ram():
    class Status(ctypes.Structure):
        _fields_ = [("size", ctypes.c_ulong), ("load", ctypes.c_ulong)] + [(n, ctypes.c_ulonglong) for n in (
            "total", "available", "total_page", "available_page", "total_virtual", "available_virtual", "extended")]

    status = Status(size=ctypes.sizeof(Status))
    if not ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(status)):
        return 1 << 62
    return min(status.available, status.available_page)


def _place(src, dst, link):
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    if link:
        try:
            if os.path.exists(dst) and os.path.samefile(src, dst):
                return
        except OSError:
            pass
    part = dst + ".part"
    if os.path.exists(part):
        os.remove(part)
    try:
        if not link:
            raise OSError
        os.link(src, part)
    except OSError:
        shutil.copyfile(src, part)
    os.replace(part, dst)


def prepare(root, exe, rom, state, tid, sha256, mute_others=True, height=360):
    home = os.path.dirname(exe)
    if not known(exe, sha256):
        raise OSError("Version d'Azahar non prise en charge pour le ×4")
    program = []
    for folder, names, found in os.walk(home):
        if folder == home:
            names[:] = [n for n in names if n.lower() not in ("user", "scripting")]
        program += [os.path.relpath(os.path.join(folder, n), home) for n in found if n.lower() != "azahar-room.exe"]
    content = files(home, tid)
    ini = shiny4._read_lines(os.path.join(home, "user", "config", "qt-config.ini"))
    custom = shiny4._read_lines(os.path.join(home, "user", "config", "custom", f"{tid:016X}.ini"))
    size, layout, swap = _layout(ini, custom, height)
    if swap:
        layout += ("[UI]", SWAP_KEY, "F24"),
    dirs = []
    for i in range(shiny4.N):
        d = os.path.join(root, "shiny4", f"azahar{i + 1}")
        for rel in program:
            _place(os.path.join(home, rel), os.path.join(d, rel), True)
        with open(os.path.join(d, os.path.basename(exe)), "rb") as f:
            if hashlib.file_digest(f, "sha256").hexdigest() != sha256:
                raise OSError("Copie d'Azahar incorrecte")
        user, part = os.path.join(d, "user"), os.path.join(d, "user.part")
        for old in (user, part):
            if os.path.isdir(old):
                shutil.rmtree(old)
        os.makedirs(os.path.join(part, "config"))
        for rel, mode, _ in content:
            _place(os.path.join(home, "user", rel), os.path.join(part, rel), mode == "link")
        if state:
            _place(state, os.path.join(part, "states", f"{tid:016X}.00.cst"), False)
        lines = list(ini)
        sound = (("[Audio]", "volume", "0"),) if i and mute_others else ()
        for section, key, value in PROFILE_INI + sound + layout:
            shiny4._force(lines, section, key + "\\default", "false")
            shiny4._force(lines, section, key, value)
        with open(os.path.join(part, "config", "qt-config.ini"), "w", encoding="utf-8", newline="\n") as f:
            f.writelines(lines)
        if custom:
            keys = (*(LAYOUT_KEYS if swap else ()), *(k for _, k, _ in sound), "frame_limit")
            forced = [line.replace("use_global=false", "use_global=true") if line.split("\\")[0].strip() in keys else line
                      for line in custom]
            with open(os.path.join(part, "config", "custom", f"{tid:016X}.ini"), "w", encoding="utf-8", newline="\n") as f:
                f.writelines(forced)
        os.replace(part, user)
        dirs.append(d)
    shiny4.KEYS.clear()
    shiny4.KEYS.update(keyboard_map(ini))
    shiny4.DS["ctr"] = size
    shiny4.S["swap"] = swap
    return f"{tid:016X}.00", dirs


def free_ports(count=shiny4.N):
    held = []
    try:
        for _ in range(count):
            held.append(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
            held[-1].bind(("127.0.0.1", 0))
        return [s.getsockname()[1] for s in held]
    finally:
        for s in held:
            s.close()


def _process(handle):
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    ntdll = ctypes.WinDLL("ntdll")
    handle = ctypes.c_void_p(int(handle))
    pointer = ctypes.c_void_p

    def read(address, size):
        data, got = ctypes.create_string_buffer(size), ctypes.c_size_t()
        if not kernel.ReadProcessMemory(handle, pointer(address), data, ctypes.c_size_t(size), ctypes.byref(got)) or got.value != size:
            raise ctypes.WinError(ctypes.get_last_error())
        return data.raw

    def write(address, data):
        old, done = ctypes.c_ulong(), ctypes.c_size_t()
        if not kernel.VirtualProtectEx(handle, pointer(address), ctypes.c_size_t(len(data)), 0x40, ctypes.byref(old)):
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            if not kernel.WriteProcessMemory(handle, pointer(address), data, ctypes.c_size_t(len(data)), ctypes.byref(done)):
                raise ctypes.WinError(ctypes.get_last_error())
        finally:
            kernel.VirtualProtectEx(handle, pointer(address), ctypes.c_size_t(len(data)), old.value, ctypes.byref(old))
        kernel.FlushInstructionCache(handle, pointer(address), ctypes.c_size_t(len(data)))

    basic = (ctypes.c_uint64 * 6)()
    if ntdll.NtQueryInformationProcess(handle, 0, ctypes.byref(basic), ctypes.sizeof(basic), None):
        raise OSError("Processus Azahar illisible")
    return read, write, struct.unpack("<Q", read(basic[1] + 0x10, 8))[0]


def set_port(handle, port):
    read, write, base = _process(handle)
    at = base + LISTEN_RVA
    if read(at, len(LISTEN_CODE)) != LISTEN_CODE:
        raise OSError("Port d'Azahar introuvable")
    want = bytearray(LISTEN_CODE)
    struct.pack_into("<H", want, PORT_AT, port)
    want[HOST_AT:HOST_AT + 4] = LOOPBACK
    write(at, bytes(want))
    if read(at, len(want)) != bytes(want):
        raise OSError("Port d'Azahar non appliqué")


def ready(ports, tid):
    for port in ports:
        rpc = azahar_reader.Rpc(port)
        try:
            if tid not in rpc.title_ids():
                return False
        finally:
            rpc.close()
    return True


def _progress(folder, start):
    try:
        with open(os.path.join(folder, "user", "log", "azahar_log.txt"), "rb") as f:
            f.seek(start)
            data = f.read()
    except OSError:
        return 0
    return 2 if b"Load completed" in data else 1 if b"Begin load" in data else 0


def _log_size(folder):
    try:
        return os.path.getsize(os.path.join(folder, "user", "log", "azahar_log.txt"))
    except OSError:
        return 0


def load(dirs, hwnds, ports, pids, alive, log=None):
    starts = [_log_size(d) for d in dirs]
    done = [0] * len(dirs)
    try:
        for _ in range(3):
            azahar_reader.PAUSE["until"] = time.time() + 25.0
            time.sleep(0.35)
            for i, hwnd in enumerate(hwnds):
                if not alive():
                    return False
                if not done[i]:
                    shiny4._fake_activate(hwnd)
                    time.sleep(0.03)
                    shiny4._post_top(hwnd, shiny4.VK_F1, False)
                    time.sleep(0.05)
                    shiny4._post_top(hwnd, shiny4.VK_F1, True)
            began = time.time()
            while alive() and time.time() - began < 20:
                time.sleep(0.1)
                done = [_progress(d, s) for d, s in zip(dirs, starts)]
                if all(x == 2 for x in done) or not all(done) and time.time() - began > 3:
                    break
            if all(done):
                break
    finally:
        azahar_reader.PAUSE["until"] = 0.0
    bad = [i + 1 for i, x in enumerate(done) if x != 2]
    if bad and alive() and log:
        log(f"[Shiny x4] état rapide non chargé dans les fenêtres {bad}")
    if not alive():
        return False
    for i in range(len(dirs)):
        if done[i] == 2 and not reseed(ports[i], pids[i]) and log:
            log(f"[Shiny x4] hasard Azahar introuvable dans la fenêtre {i + 1}")
    return not bad


def player_layout(hwnd):
    shiny4._fake_activate(hwnd)
    time.sleep(0.05)
    shiny4._post_top(hwnd, 0x87, False)
    time.sleep(0.08)
    shiny4._post_top(hwnd, 0x87, True)


def _ram_zones(host):
    found, at, info = [], 0, azahar_reader._MBI()
    while host.k.VirtualQueryEx(host.h, ctypes.c_void_p(at), ctypes.byref(info), ctypes.sizeof(info)):
        base = info.BaseAddress or 0
        if info.State == 0x1000 and info.Type == 0x20000 and info.Protect == 4 and info.RegionSize == HOST_RAM:
            found.append(base)
        at = base + info.RegionSize
        if at >= 0x7FFFFFFF0000:
            break
    return found


def _host_write(reader, address):
    try:
        reader.host = reader.host or azahar_reader.HostMem(reader.pid)
        for _ in range(10):
            for zone in _ram_zones(reader.host):
                delta = zone + 0x40 - 0x30000000
                want = reader.rpc.read(address, 64)
                if want and len(set(want)) > 16 and reader.host.read(address + delta, 64) == want:
                    return lambda at, data: reader.host.write(at + delta, data)
            time.sleep(0.1)
    except OSError:
        pass
    return None


def _moving(rpc, index):
    first = rpc.read(index, 4)
    for _ in range(20):
        time.sleep(0.05)
        now = rpc.read(index, 4)
        if not first or not now or struct.unpack("<I", now)[0] > 624:
            return False
        if now != first:
            return True
    return False


def reseed(port, pid):
    reader = azahar_reader.AzaharReader(port, pid)
    try:
        for _ in range(10):
            if reader.detect():
                break
            time.sleep(0.2)
        where = RNG.get((reader.game or {}).get("key"))
        if not where:
            return False
        table, index, tiny = where
        at, state = reader.rpc.read(index, 4), reader.rpc.read(table, RNG_STATE)
        if not at or not state or struct.unpack("<I", at)[0] > 624 or len(set(state)) < 64:
            return False
        write = reader.rpc.write
        if table >= 0x30000000:
            write = _host_write(reader, table) if _moving(reader.rpc, index) else None
        if not write:
            return False
        state = reader.rpc.read(table, RNG_STATE)
        ok = write(table, os.urandom(RNG_STATE)) and reader.rpc.read(table, RNG_STATE) != state
        ok = write(index, struct.pack("<I", 624)) and ok
        if tiny:
            ok = write(tiny, os.urandom(16)) and ok
        return bool(ok)
    finally:
        reader.close()


def read(pid, port):
    if time.time() < azahar_reader.PAUSE["until"]:
        return None
    reader = READERS.get(pid)
    if reader is None:
        reader = READERS[pid] = azahar_reader.AzaharReader(port, pid)
        reader.asked = 0.0
    now = time.time()
    if reader.game is None:
        if now - reader.asked < 1.0:
            return [], [], False
        reader.asked = now
        reader.detect()
    party = reader.party() if reader.game else None
    if party is None:
        reader.game = None
        return [], [], False
    return party, reader.opponents(party, now), bool(party)


def forget():
    while READERS:
        READERS.popitem()[1].close()


def save_pairs(folder, home, tid):
    title = os.path.join("user", "sdmc", "Nintendo 3DS", "0" * 32, "0" * 32, "title", "00040000", f"{tid & 0xFFFFFFFF:08x}", "data")
    names = {os.path.join("00000001", "main"), "00000001.metadata"}
    for base, _, found in os.walk(os.path.join(folder, title)):
        names |= {os.path.relpath(os.path.join(base, n), os.path.join(folder, title)) for n in found}
    first = os.path.join("00000001", "main")
    rows = [first] + sorted(names - {first})
    return [(os.path.join(folder, title, n), os.path.join(home, title, n)) for n in rows]
