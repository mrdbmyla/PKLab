import ctypes
from azahar_moves import battle_moves
import random
import re
import socket
import struct
import threading
import time

import osdep
from engine import party_status
from pokedata import ABILITIES, NATURES

RPC_PORT = 45987
RPC_VERSION = 2
REQ_READ, REQ_WRITE, REQ_PROCESSES = 1, 2, 3
MAX_CHUNK = 32 * 1024
HEAD = 0x50
TEAM = 0x1C

GAMES = {
    0x0004000000055E00: {"key": "POKEMON Y", "party": 0x08CE1CE8, "stride": 0x1E4, "stats": 0x158,
                         "battle": (0x081F0000, 0x08220000), "money": 0x08C6A69C,
                         "pockets": {1: (0x08C67554, 400), 50: (0x08C67EBC, 64)}, "pos": (0x08C67180, 0x08C67190), "repel": (0x08C7D22A, 250), "me": 0x08C79C2C, "expall": (0x08C6A6C0, 8),
                         "expcode": 0x34EF30, "keyitems": (0x08C67B94, 96),
                         "dex": (0x08C7A8D0, 8, 721)},
    0x000400000011C400: {"key": "POKEMON OR", "party": 0x08CF727C, "stride": 0x1E4, "stats": 0x158,
                         "battle": (0x081F0000, 0x08220000), "money": 0x08C6DDD0,
                         "pockets": {1: (0x08C6AC80, 400), 50: (0x08C6B5F0, 64)}, "pos": (0x08C6A7B2, 0x08C6A7C0), "repel": (0x08C8147E, 250), "me": 0x08C7D350, "expall": (0x08C6DDF4, 8),
                         "expcode": 0x3674D4, "keyitems": (0x08C6B2C0, 96),
                         "dex": (0x08C7DFF4, 8, 721)},
    0x00040000001B5000: {"key": "POKEMON US", "party": 0x33F7FA44, "stride": 0x1E4, "stats": 0x158,
                         "battle": (0x30000000, 0x30020000), "money": 0x33015210,
                         "pockets": {1: (0x33011934, 427, 7), 50: (0x330124A8, 60, 7)}, "pos": (0x300019CC, None), "repel": (0x33013958, 500), "me": 0x33012818, "clock": 0x330154B0, "expall": (0x33015214, 1),
                         "expcode": 0x31BC00, "keyitems": (0x33011FE0, 198),
                         "dex": (0x33013D08, 0x88, 807)},
    0x0004000000164800: {"key": "POKEMON S", "party": 0x34195E10, "stride": 0x1E4, "stats": 0x158,
                         "battle": (0x30000000, 0x30020000), "money": 0x330D8FC0,
                         "pockets": {1: (0x330D5934, 430, 7), 50: (0x330D647C, 64, 7)}, "pos": (0x3038244A, None), "repel": (0x330D7898, 500), "me": 0x330D67D0, "clock": 0x330D9238, "expall": (0x330D8FC4, 1),
                         "expcode": 0x313AE8, "keyitems": (0x330D5FEC, 184),
                         "dex": (0x330D7CC0, 0x88, 802)},
}
for _tid, _twin, _key in ((0x0004000000055D00, 0x0004000000055E00, "POKEMON X"),
                          (0x000400000011C500, 0x000400000011C400, "POKEMON AS"),
                          (0x00040000001B5100, 0x00040000001B5000, "POKEMON UM"),
                          (0x0004000000175E00, 0x0004000000164800, "POKEMON M")):
    GAMES[_tid] = dict(GAMES[_twin], key=_key)

ORDER = ["ABCD", "ABDC", "ACBD", "ACDB", "ADBC", "ADCB", "BACD", "BADC", "BCAD", "BCDA", "BDAC", "BDCA",
         "CABD", "CADB", "CBAD", "CBDA", "CDAB", "CDBA", "DABC", "DACB", "DBAC", "DBCA", "DCAB", "DCBA"]
SHINY_THRESHOLD = 16
ARM_NOP = b"\x00\xf0\x20\xe3"
EXP_CHECK = re.compile(rb"\xd8\x10\xa0\xe3...\xeb\x00\x00\x50\xe3(?:..[\xc4\xc6]\x05...\x0a|\x00\xf0\x20\xe3\x00\xf0\x20\xe3)", re.S)


PAUSE = {"until": 0.0}


class Rpc:
    def __init__(self, port=RPC_PORT, timeout=0.3):
        self.addr = ("127.0.0.1", port)
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.sock.settimeout(timeout)
        self.lock = threading.Lock()

    def close(self):
        try:
            self.sock.close()
        except OSError:
            pass

    def _request(self, kind, payload, tries=2):
        if time.time() < PAUSE["until"]:
            return None
        with self.lock:
            return self._request_locked(kind, payload, tries)

    def _request_locked(self, kind, payload, tries):
        for _ in range(tries):
            rid = random.getrandbits(32)
            self.sock.sendto(struct.pack("<IIII", RPC_VERSION, rid, kind, len(payload)) + payload, self.addr)
            try:
                while True:
                    reply = self.sock.recv(MAX_CHUNK + 0x10)
                    if len(reply) < 0x10:
                        continue
                    ver, got, rkind, size = struct.unpack_from("<IIII", reply)
                    if ver == RPC_VERSION and got == rid and rkind == kind and size == len(reply) - 0x10:
                        return reply[0x10:]
            except socket.timeout:
                continue
            except OSError:
                return None
        return None

    def read(self, addr, size):
        out = bytearray()
        while size > 0:
            n = min(size, MAX_CHUNK)
            data = self._request(REQ_READ, struct.pack("<II", addr, n))
            if not data:
                return None
            out += data
            addr += len(data)
            size -= len(data)
        return bytes(out)

    def write(self, addr, data):
        return self._request(REQ_WRITE, struct.pack("<II", addr, len(data)) + data) is not None

    def title_ids(self):
        data = self._request(REQ_PROCESSES, struct.pack("<II", 0, 0x7FFFFFFF))
        if not data or len(data) < 4:
            return []
        count = struct.unpack_from("<I", data)[0]
        ids = []
        for i in range(count):
            off = 4 + 0x14 * i
            if off + 0x14 > len(data):
                break
            ids.append(struct.unpack_from("<IQ", data, off)[1])
        return ids


class _MBI(ctypes.Structure):
    _fields_ = [("BaseAddress", ctypes.c_void_p), ("AllocationBase", ctypes.c_void_p),
                ("AllocationProtect", ctypes.c_ulong), ("PartitionId", ctypes.c_ushort),
                ("RegionSize", ctypes.c_size_t), ("State", ctypes.c_ulong),
                ("Protect", ctypes.c_ulong), ("Type", ctypes.c_ulong)]


HOST_RAM = 0x10001000


def ram_zones(host):
    found, at, info = [], 0, _MBI()
    while host.k.VirtualQueryEx(host.h, ctypes.c_void_p(at), ctypes.byref(info), ctypes.sizeof(info)):
        base = info.BaseAddress or 0
        if info.State == 0x1000 and info.Type == 0x20000 and info.Protect == 4 and info.RegionSize == HOST_RAM:
            found.append(base)
        at = base + info.RegionSize
        if at >= 0x7FFFFFFF0000:
            break
    return found


class HostMem:
    def __init__(self, pid):
        self.k = ctypes.WinDLL("kernel32", use_last_error=True)
        self.k.OpenProcess.restype = ctypes.c_void_p
        self.k.VirtualQueryEx.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.POINTER(_MBI), ctypes.c_size_t]
        self.k.ReadProcessMemory.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t,
                                             ctypes.POINTER(ctypes.c_size_t)]
        self.k.WriteProcessMemory.argtypes = self.k.ReadProcessMemory.argtypes
        self.h = self.k.OpenProcess(0x0438, False, pid)
        if not self.h:
            raise OSError("processus Azahar inaccessible")

    def close(self):
        self.k.CloseHandle.argtypes = [ctypes.c_void_p]
        self.k.CloseHandle(self.h)

    def read(self, addr, size):
        buf = ctypes.create_string_buffer(size)
        n = ctypes.c_size_t()
        if not self.k.ReadProcessMemory(self.h, ctypes.c_void_p(addr), buf, size, ctypes.byref(n)):
            return None
        return buf.raw[:n.value]

    def write(self, addr, data):
        n = ctypes.c_size_t()
        return bool(self.k.WriteProcessMemory(self.h, ctypes.c_void_p(addr), data, len(data), ctypes.byref(n)))

    def find(self, needle):
        addr, mbi, hits = 0, _MBI(), []
        while self.k.VirtualQueryEx(self.h, ctypes.c_void_p(addr), ctypes.byref(mbi), ctypes.sizeof(mbi)):
            base, size = mbi.BaseAddress or 0, mbi.RegionSize
            if mbi.State == 0x1000 and mbi.Type == 0x20000 and mbi.Protect == 0x04:
                off = 0
                while off < size:
                    data = self.read(base + off, min(size - off, (4 << 20) + len(needle)))
                    if data:
                        i = data.find(needle)
                        while i != -1:
                            hits.append(base + off + i)
                            if len(hits) > 8:
                                return hits
                            i = data.find(needle, i + 1)
                    off += 4 << 20
            addr = base + size
            if not size or addr >= 0x7FFFFFFF0000:
                break
        return hits


STAGES6 = 0x104

def _keys(seed, count):
    out = []
    for _ in range(count):
        seed = (seed * 0x41C64E6D + 0x6073) & 0xFFFFFFFF
        out.append(seed >> 16)
    return out


def _xor(data, keys):
    words = struct.unpack(f"<{len(data) // 2}H", data)
    return struct.pack(f"<{len(words)}H", *(w ^ k for w, k in zip(words, keys)))


def decrypt_pk6(raw):
    ec = struct.unpack_from("<I", raw)[0]
    body = _xor(raw[8:232], _keys(ec, 112))
    order = ORDER[((ec >> 13) & 31) % 24]
    blocks = [body[56 * i:56 * (i + 1)] for i in range(4)]
    return raw[:8] + b"".join(blocks[order.index(c)] for c in "ABCD")


def encrypt_pk6(pk):
    pk = bytearray(pk[:232])
    struct.pack_into("<H", pk, 6, sum(struct.unpack_from("<112H", pk, 8)) & 0xFFFF)
    ec = struct.unpack_from("<I", pk)[0]
    order = ORDER[((ec >> 13) & 31) % 24]
    plain = {c: bytes(pk[8 + 56 * i:64 + 56 * i]) for i, c in enumerate("ABCD")}
    return bytes(pk[:8]) + _xor(b"".join(plain[c] for c in order), _keys(ec, 112))


def checksum_ok(pk):
    return sum(struct.unpack_from("<112H", pk, 8)) & 0xFFFF == struct.unpack_from("<H", pk, 6)[0]


def decode_mon(raw, stats_off):
    ec = struct.unpack_from("<I", raw)[0]
    if not any(raw[:232]):
        return None
    pk = decrypt_pk6(raw[:232])
    if not checksum_ok(pk):
        return None
    species = struct.unpack_from("<H", pk, 0x08)[0]
    if not 1 <= species <= 807:
        return None
    stats = _xor(raw[stats_off:stats_off + 28], _keys(ec, 14))
    level, hp_cur, hp_max = stats[4], *struct.unpack_from("<HH", stats, 8)
    if not (1 <= level <= 100 and 1 <= hp_max <= 999 and hp_cur <= hp_max):
        return None
    tid, sid = struct.unpack_from("<HH", pk, 0x0C)
    pid = struct.unpack_from("<I", pk, 0x18)[0]
    ab_num = pk[0x15]
    a1, a2, hidden = ABILITIES.get(species, (None, None, None))
    ability = {1: a1, 2: a2 or a1, 4: hidden or a1}.get(ab_num, a1)
    iv = struct.unpack_from("<I", pk, 0x74)[0]
    ivs = {k: (iv >> (5 * i)) & 31 for i, k in enumerate(("hp", "atk", "def", "spe", "spa", "spd"))}
    evs = dict(zip(("hp", "atk", "def", "spe", "spa", "spd"), pk[0x1E:0x24]))
    return {
        "evs": evs, "hpFixedPower": True,
        "species": species, "form": pk[0x1D] >> 3, "hpCur": hp_cur, "hpMax": hp_max, "level": level,
        "ability": ability, "nature": NATURES.get(pk[0x1C] + 1), "ivs": ivs, "pid": pid,
        "shiny": (tid ^ sid ^ (pid >> 16) ^ (pid & 0xFFFF)) < SHINY_THRESHOLD,
        "status": party_status(stats[0]), "ot": (tid, sid), "gender": {0: "M", 1: "F"}.get(pk[0x1D] >> 1 & 3),
    }


BATTLE_PK_STATS = 0x158
MAX_MONEY = 9999999
ITEM_CAP = 999


def _battle_status(head, gen7=False):
    if gen7:
        para, sleep, frz, burn, psn = struct.unpack_from("<9I", head, 0x28)[::2]
        if sleep & 7:
            return max(1, min(7, (sleep >> 8) & 7))
    else:
        para, sleep, frz, burn, psn = struct.unpack_from("<5I", head, 0x20)
        if sleep & 7:
            return max(1, min(7, (sleep >> 3) & 0xFF))
    if frz & 7:
        return 0x20
    if para & 7:
        return 0x40
    if burn & 7:
        return 0x10
    if psn & 7:
        return 0x08
    return 0


class AzaharReader:
    def __init__(self, port=RPC_PORT, pid=None):
        self.rpc = Rpc(port)
        self.pid = pid
        self.host = None
        self.host_delta = {}
        self.game = None
        self.title = None
        self.battle_table = None
        self.battle_scan_at = 0.0
        self.exp_addr = None
        self.exp_code_old = None
        self.exp_synced = False

    def close(self):
        self.rpc.close()
        if self.host is not None:
            self.host.close()
            self.host = None

    def detect(self):
        for tid in self.rpc.title_ids():
            base = tid & 0xFFFFFFFF00FFFFFF if tid & 0x80000000 else tid
            if base in GAMES:
                self.title, self.game = tid, GAMES[base]
                return self.game["key"]
        self.title, self.game = None, None
        return None

    def party(self):
        g = self.game
        if not g:
            return None
        size = g["stride"] * 5 + max(232, g["stats"] + 28)
        raw = self.rpc.read(g["party"], size)
        if raw is None:
            return None
        mons = []
        for i in range(6):
            m = decode_mon(raw[g["stride"] * i:g["stride"] * i + max(232, g["stats"] + 28)], g["stats"])
            if m is None:
                break
            mons.append(m)
        return mons

    def _battle_mon(self, x, head=None):
        head = head or self.rpc.read(x, HEAD)
        if not head or len(head) < HEAD:
            return None
        holder, zero, _, sp, mx, cur = struct.unpack_from("<IIIHHH", head)
        if zero or not (0x08000000 <= holder < 0x40000000) or not (1 <= sp <= 807) or not (1 <= mx <= 999) or cur > mx:
            return None
        ptr = self.rpc.read(holder + 4, 4)
        if not ptr:
            return None
        pk_addr = struct.unpack("<I", ptr)[0]
        if not 0x08000000 <= pk_addr < 0x40000000:
            return None
        raw = self.rpc.read(pk_addr, BATTLE_PK_STATS + 28)
        m = decode_mon(raw, BATTLE_PK_STATS) if raw else None
        if not m or m["species"] != sp or m["hpMax"] != mx:
            return None
        m["hpCur"] = cur
        gen7 = (self.game or {}).get("battle", (0,))[0] >= 0x30000000
        m["status"] = _battle_status(head, gen7)
        mv = battle_moves(self.rpc.read(x + (0x1FC if gen7 else 0x116), 56))
        if mv:
            m["moves"], m["pp"] = mv
        so = 0x1EA if gen7 else STAGES6
        if so is not None:
            r = self.rpc.read(x + so, 7)
            if r and len(r) == 7:
                sg = [r[0] - 6, r[1] - 6, r[4] - 6, r[2] - 6, r[3] - 6, r[5] - 6, r[6] - 6]
                if all(-6 <= v <= 6 for v in sg):
                    m["stages"] = sg
        return m

    def _teams(self, raw, lo, hi):
        teams = []
        for off in range(0, TEAM * 4, TEAM):
            words = struct.unpack_from("<7I", raw, off)
            count = words[6]
            if count > 6 or any(not lo <= x < hi or x % 4 for x in words[:count]) or any(words[count:6]):
                return []
            teams.append(words[:count])
        return teams if teams[0] and teams[1] else []

    def _find_table(self, lo, hi):
        raw = b"".join(self.rpc.read(base, MAX_CHUNK) or bytes(MAX_CHUNK) for base in range(lo, hi, MAX_CHUNK))
        words = memoryview(raw).cast("I")
        for i in range(len(words) - TEAM):
            if lo <= words[i] < hi and 1 <= words[i + 6] <= 6 and 1 <= words[i + 13] <= 6:
                teams = self._teams(raw[4 * i:4 * i + TEAM * 4], lo, hi)
                if teams and self._battle_mon(teams[0][0]) and self._battle_mon(teams[1][0]):
                    return lo + 4 * i
        return None

    def _word(self, addr):
        raw = self.rpc.read(addr, 4)
        return struct.unpack("<I", raw)[0] if raw and len(raw) == 4 else 0

    def _battle_style(self, table):
        gen7 = table >= 0x30000000
        setup = self._word(table - (4 if gen7 else 0x7C))
        if gen7 and setup:
            setup = self._word(setup + 0xC)
        raw = self.rpc.read(setup, 2) if 0x08000000 <= setup < 0x40000000 else None
        return raw[1] if raw and len(raw) == 2 and raw[1] <= (3 if gen7 else 4) else 0

    def opponents(self, party, now):
        window = (self.game or {}).get("battle")
        if not window:
            return []
        for known in (True, False):
            if not known:
                if now - self.battle_scan_at < 0.5:
                    return []
                self.battle_scan_at = now
                self.battle_table = self._find_table(*window)
            if self.battle_table is None:
                continue
            raw = self.rpc.read(self.battle_table, TEAM * 4)
            teams = self._teams(raw, *window) if raw and len(raw) == TEAM * 4 else []
            sides = [[[self._battle_mon(x) for x in team] for team in teams[side::2] if team] for side in (0, 1)]
            if teams and any(m for team in sides[0] for m in team) and any(m for team in sides[1] for m in team):
                style = self._battle_style(self.battle_table)
                for side, front in zip(sides, (1, 5) if style == 4 else (min(3, style + 1),) * 2):
                    for team in side:
                        for m in team[:max(1, front // len(side))]:
                            if m:
                                m["active"] = True
                mine, foes = ([m for team in side for m in team if m] for side in sides)
                self._live_mine(mine, party)
                if len(foes) > 1 and self.is_wild(foes):
                    for m in foes:
                        if m["hpCur"] > 0:
                            m["active"] = True
                return foes
            self.battle_table = None
        return []

    @staticmethod
    def _live_mine(mons, party):
        by_pid = {m["pid"]: m for m in party or []}
        for m in mons:
            p = by_pid.get(m["pid"])
            if p is not None and m.get("active"):
                p["active"] = True
            if p is not None:
                p["hpCur"], p["hpMax"], p["status"] = m["hpCur"], m["hpMax"], m["status"]
                p["level"] = max(p.get("level") or 0, m["level"])
                if m.get("moves"):
                    p["moves"], p["pp"] = m["moves"], m["pp"]
                if m.get("stages") is not None:
                    p["stages"] = m["stages"]

    def is_wild(self, opponents):
        addr = (self.game or {}).get("me")
        raw = self.rpc.read(addr, 4) if addr and opponents else None
        if not raw or len(raw) < 4 or not any(raw):
            return None
        me = struct.unpack("<HH", raw)
        return all(m["ot"] == me for m in opponents)

    def position(self):
        pos = (self.game or {}).get("pos")
        if not pos:
            return None
        z = self.rpc.read(pos[0], 2)
        if not z:
            return None
        out = {"zone": struct.unpack("<H", z)[0], "x": None, "y": None, "h": None}
        c = self.rpc.read(pos[1], 12) if pos[1] else None
        if c:
            x, h, y = struct.unpack("<3f", c)
            out.update(x=round(x / 18), y=round(y / 18), h=h)
        return out

    def _delta(self, addr):
        key = addr & 0xF0000000
        cmp = self.rpc.read(addr & ~0xF, 0x40)
        if not cmp:
            return None
        if key in self.host_delta and self.host.read((addr & ~0xF) + self.host_delta[key], 0x40) == cmp:
            return self.host_delta[key]
        g = self.game or {}
        party = g.get("party", 0)
        if key == party & 0xF0000000 == 0x30000000 and isinstance(self.host, HostMem):
            mark = self.rpc.read(party, 0x40)
            for zone in ram_zones(self.host) if mark and len(set(mark)) > 24 else ():
                delta = zone + 0x40 - 0x30000000
                if self.host.read(party + delta, 0x40) == mark and self.host.read((addr & ~0xF) + delta, 0x40) == cmp:
                    self.host_delta[key] = delta
                    return delta
        anchors = []
        if g.get("party") and g["party"] & 0xF0000000 == key:
            anchors.append(g["party"])
        anchors += [(addr & ~0xFF) + d for d in range(0, 0x800, 0x100)] + [(addr & ~0xFF) - d for d in range(0x100, 0x800, 0x100)]
        tries = 0
        for probe in anchors:
            needle = self.rpc.read(probe, 0x100)
            if not needle or needle.count(0) > 0xC0 or len(set(needle)) < 24:
                continue
            tries += 1
            for found in self.host.find(needle):
                delta = found - probe
                if self.host.read((addr & ~0xF) + delta, 0x40) == cmp:
                    self.host_delta[key] = delta
                    return delta
            if tries >= 4:
                break
        return None

    def _read_retry(self, addr, size):
        for _ in range(4):
            got = self.rpc.read(addr, size)
            if got is not None:
                return got
            time.sleep(0.25)
        return None

    def _written(self, addr, data):
        return self._read_retry(addr, len(data)) == data

    def write(self, addr, data):
        if self.rpc.write(addr, data) and self._written(addr, data):
            return True
        if not self.pid:
            return False
        try:
            if self.host is None:
                self.host = HostMem(self.pid) if osdep.IS_WIN else osdep.ProcMem(
                    osdep.find_process(osdep.LINUX_EMU_NAMES["azahar"], self.pid) or self.pid)
            delta = self._delta(addr)
            if delta is None:
                return False
            return self.host.write(addr + delta, data) and self._written(addr, data)
        except OSError:
            return False

    def balls(self):
        pocket = (self.game or {}).get("pockets", {}).get(1)
        if not pocket:
            return None
        start, count = pocket[0], pocket[1]
        raw = self.rpc.read(start, count * 4)
        if not raw:
            return None
        out = []
        for (w,) in struct.iter_unpack("<I", raw):
            i, q = ((w & 0x3FF, (w >> 10) & 0x3FF) if len(pocket) > 2 else (w & 0xFFFF, w >> 16))
            if i and q and (i <= 16 or 492 <= i <= 500 or i in (576, 851)):
                out.append([i, q])
        return out

    def clock_shift(self):
        addr = (self.game or {}).get("clock")
        raw = self.rpc.read(addr - 0x48, 0x50) if addr else None
        if not raw or len(raw) < 0x50 or raw[:4] != b"\x11\x09\x11\x20":
            return None
        secs = struct.unpack_from("<Q", raw, 0x48)[0]
        return secs // 3600 % 24 if secs <= 48 * 3600 else None

    def owned(self):
        dex = (self.game or {}).get("dex")
        if not dex:
            return None
        bits = self.rpc.read(dex[0] + dex[1], (dex[2] + 7) // 8)
        if not bits or len(bits) < (dex[2] + 7) // 8:
            return None
        return {n for n in range(1, dex[2] + 1) if bits[(n - 1) >> 3] >> ((n - 1) & 7) & 1}

    def cheats(self):
        g = self.game or {}
        out = []
        if g.get("pockets"):
            out += [k for k, item in (("master_ball", 1), ("rare_candy", 50)) if item in g["pockets"]]
        if g.get("money"):
            out.append("money")
        if g.get("repel"):
            out.append("repel")
        if g.get("expall"):
            out.append("exp_share")
        return out

    def exp_code(self):
        if self.exp_addr:
            raw = self._read_retry(self.exp_addr, 20)
            return raw if raw and EXP_CHECK.match(raw) else None
        known = self.game["expcode"]
        for addr, size in ((known, 20), (0x300000, 0x80000)):
            data = b""
            while len(data) < size:
                part = self._read_retry(addr + len(data), min(0x400, size - len(data)))
                if not part:
                    return None
                data += part
            hits = [m.start() for m in EXP_CHECK.finditer(data) if not m.start() % 4]
            if len(hits) == 1:
                self.exp_addr = addr + hits[0]
                return data[hits[0]:hits[0] + 20]
        return None

    def patch_exp_code(self, on):
        raw = self.exp_code()
        if raw is None:
            return False
        done = raw[12:20] == ARM_NOP * 2
        if on == done:
            return True
        if on:
            self.exp_code_old = raw[12:20]
        elif not self.exp_code_old:
            return False
        return self.write(self.exp_addr + 12, ARM_NOP * 2 if on else self.exp_code_old)

    def has_exp_share(self):
        addr, n = self.game["keyitems"]
        raw = self._read_retry(addr, n * 4)
        mask = 0x3FF if addr >= 0x30000000 else 0xFFFF
        return bool(raw) and any(w & mask == 216 for w in struct.unpack(f"<{n}I", raw))

    def exp_all(self):
        flag = (self.game or {}).get("expall")
        raw = self._read_retry(flag[0], 4) if flag else None
        if not raw:
            return None
        if not raw[0] & flag[1]:
            return False
        code = self.exp_code()
        return bool(code and code[12:20] == ARM_NOP * 2) or self.has_exp_share()

    def set_exp_all(self, on):
        flag = (self.game or {}).get("expall")
        raw = self._read_retry(flag[0], 4) if flag else None
        if not raw:
            return False, "Lecture mémoire impossible"
        if not self.patch_exp_code(on) and on:
            return False, "calcul d'expérience introuvable"
        v = raw[0] | flag[1] if on else raw[0] & ~flag[1] & 0xFF
        return (True, None) if self.write(flag[0], bytes([v]) + raw[1:4]) else (False, "Écriture impossible")

    def set_repel(self):
        rep = (self.game or {}).get("repel")
        if not rep:
            return False, "Repousse non disponible pour ce jeu"
        return (True, None) if self.write(rep[0], struct.pack("<H", rep[1])) else (False, "Écriture impossible")

    def gen(self):
        return 6 if (self.game or {}).get("key") in ("POKEMON X", "POKEMON Y", "POKEMON OR", "POKEMON AS") else 7

    def heal_party(self, pp_of):
        g = self.game
        if not g:
            return False, "Aucun jeu 3DS détecté"
        span = max(232, g["stats"] + 28)
        n = 0
        for i in range(6):
            addr = g["party"] + g["stride"] * i
            raw = self._read_retry(addr, span)
            if raw is None or decode_mon(raw, g["stats"]) is None:
                break
            ec = struct.unpack_from("<I", raw)[0]
            pk = bytearray(decrypt_pk6(raw[:232]))
            for k in range(4):
                mv = struct.unpack_from("<H", pk, 0x5A + 2 * k)[0]
                base = pp_of(mv) if mv else 0
                if base:
                    pk[0x62 + k] = min(255, base + base * pk[0x66 + k] // 5)
            stats = bytearray(_xor(raw[g["stats"]:g["stats"] + 28], _keys(ec, 14)))
            struct.pack_into("<I", stats, 0, 0)
            stats[8:10] = stats[10:12]
            enc = encrypt_pk6(pk)
            if enc != raw[:232] and not self.write(addr, enc):
                return False, "Écriture impossible"
            if not self.write(addr + g["stats"], _xor(bytes(stats), _keys(ec, 14))):
                return False, "Écriture impossible"
            n += 1
        return (True, None) if n else (False, "Équipe non localisée")

    def set_max_money(self):
        addr = (self.game or {}).get("money")
        if not addr:
            return False, "Argent non configuré pour ce jeu"
        cur = self._read_retry(addr, 4)
        if not cur:
            return False, "Lecture mémoire impossible"
        if struct.unpack("<I", cur)[0] > MAX_MONEY:
            return False, "Adresse argent non confirmée (valeur actuelle improbable)"
        ok = self.write(addr, struct.pack("<I", MAX_MONEY))
        return ok, None if ok else "Écriture impossible"

    def give_item(self, item_id, qty):
        pocket = (self.game or {}).get("pockets", {}).get(item_id)
        if not pocket:
            return False, "Objet non configuré pour ce jeu"
        start, count = pocket[0], pocket[1]
        packed = len(pocket) > 2
        raw = self.rpc.read(start, count * 4)
        if not raw:
            return False, "Lecture mémoire impossible"
        words = [w for (w,) in struct.iter_unpack("<I", raw)]
        if packed:
            slots = [(w & 0x3FF, (w >> 10) & 0x3FF) for w in words]
        else:
            slots = [(w & 0xFFFF, w >> 16) for w in words]
        if any(q > ITEM_CAP or (i == 0 and q) for i, q in slots):
            return False, "Sac non reconnu (valeurs improbables)"
        n = next((k for k, (i, _) in enumerate(slots) if i == item_id), None)
        if n is None:
            n = next((k for k, (i, _) in enumerate(slots) if i == 0), None)
        if n is None:
            return False, "Poche pleine (aucun emplacement libre)"
        have = slots[n][1] if slots[n][0] == item_id else 0
        q = min(have + qty, ITEM_CAP)
        if packed:
            keep = words[n] & ~0xFFFFF if slots[n][0] == item_id else 0
            data = struct.pack("<I", keep | item_id | (q << 10))
        else:
            data = struct.pack("<HH", item_id, q)
        ok = self.write(start + 4 * n, data)
        return ok, None if ok else "Écriture impossible"
