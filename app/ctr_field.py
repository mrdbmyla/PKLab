import math
import struct
import threading
import time

import numpy

import azahar_reader
import osdep

GEN7 = ("POKEMON S", "POKEMON M", "POKEMON US", "POKEMON UM")
UNIT = {6: 2.0, 7: 8.0}
FOVY = {6: math.radians(30.0), 7: math.radians(35.0)}
HEIGHT = {6: 36.0, 7: 105.0}
TILE = {6: 24.0, 7: 105.0}
RUN_SPEED = {6: 115.0, 7: 500.0}
RIDE_SPEED = {6: 220.0, 7: 800.0}
HEAPS = {6: (0x08000000, 0x0A000000), 7: (0x30000000, 0x34000000)}
GEN7_POS = {0x300019CC: 0x30001B2C}
GEN7_RIDE = {0x300019CC: 0x3000F174}
CHUNK = 1 << 20
SEARCH_RETRY = 2.0
WORLD_LIMIT = 70000.0


def gen_of(game_key):
    return 7 if game_key in GEN7 else 6


def _finite(values):
    return all(math.isfinite(v) and abs(v) < WORLD_LIMIT for v in values)


def _view_ok(matrix):
    if matrix is None or not numpy.all(numpy.isfinite(matrix)):
        return False
    rotation = matrix[:, :3]
    return (abs(matrix[0, 1]) < 1e-6 and 0.3 < matrix[1, 1] <= 1.0001
            and numpy.abs(rotation @ rotation.T - numpy.eye(3)).max() < 2e-3)


def in_front(matrix, point, spread=0.6):
    v = matrix @ numpy.array([point[0], point[1], point[2], 1.0])
    return -5000.0 < v[2] < -20.0 and abs(v[0]) < spread * -v[2] and abs(v[1]) < spread * -v[2]


def yaw_of(matrix):
    back = matrix[2, :3]
    return math.atan2(back[0], back[2])


class Memory:
    def __init__(self, reader):
        self.reader = reader
        self.host = None
        self.delta = {}
        self.failed = {}
        self.lock = threading.Lock()

    def close(self):
        if self.host is not None:
            try:
                self.host.close()
            except Exception:
                pass
            self.host = None

    def _open(self):
        if self.host is None:
            pid = self.reader.pid
            if not pid:
                return None
            self.host = azahar_reader.HostMem(pid) if osdep.IS_WIN else osdep.ProcMem(
                osdep.find_process(osdep.LINUX_EMU_NAMES["azahar"], pid) or pid)
        return self.host

    def _delta(self, address):
        key = address & 0xF0000000
        if key in self.delta:
            return self.delta[key]
        with self.lock:
            if key in self.delta:
                return self.delta[key]
            if time.monotonic() < self.failed.get(key, 0.0):
                return None
            host = self._open()
            if host is None:
                return None
            rpc = self.reader.rpc
            for probe in [address + step for step in range(0, 0x40000, 0x1000)]:
                needle = rpc.read(probe, 0x100)
                if not needle or needle.count(0) > 0xC0 or len(set(needle)) < 24:
                    continue
                for found in host.find(needle):
                    check = rpc.read(probe + 0x2000, 0x40)
                    if check and host.read(found + 0x2000, 0x40) == check:
                        self.delta[key] = found - probe
                        return self.delta[key]
                break
            self.failed[key] = time.monotonic() + 5.0
            return None

    def read(self, address, size):
        delta = self._delta(address)
        if delta is None:
            return None
        data = self.host.read(address + delta, size)
        return data if data and len(data) == size else None

    def floats(self, low, high):
        chunks = []
        for start in range(low, high, CHUNK):
            data = self.read(start, CHUNK)
            chunks.append(data if data else bytes(CHUNK))
        return numpy.frombuffer(b"".join(chunks), dtype="<f4")


def find_views(values, base, point):
    count = len(values) - 12
    index = numpy.arange(count)
    with numpy.errstate(all="ignore"):
        first = values[:count]
        keep = ((values[1:count + 1] == 0) & (numpy.abs(first * first + values[2:count + 2] ** 2 - 1) < 1e-3)
                & (values[5:count + 5] > 0.3) & (values[5:count + 5] <= 1.0001))
    found = []
    for k in index[keep]:
        matrix = values[k:k + 12].reshape(3, 4).astype(float)
        if _view_ok(matrix) and in_front(matrix, point):
            found.append((base + 4 * int(k), matrix))
    return found


class Camera:
    def __init__(self, memory, gen):
        self.memory, self.gen = memory, gen
        self.address = None
        self.matrix = None
        self.searching = False
        self.next_search = 0.0
        self.backoff = SEARCH_RETRY
        self.misses = 0

    def reset(self):
        self.address, self.matrix, self.misses = None, None, 0
        self.next_search, self.backoff = 0.0, SEARCH_RETRY

    def _read(self):
        if self.address is None:
            return None
        data = self.memory.read(self.address, 48)
        if not data:
            return None
        matrix = numpy.frombuffer(data, dtype="<f4").reshape(3, 4).astype(float)
        return matrix if _view_ok(matrix) else None

    def _search(self, point):
        try:
            low, high = HEAPS[self.gen]
            found = find_views(self.memory.floats(low, high), low, point)
            best = None
            for address, matrix in found:
                v = matrix @ numpy.array([*point, 1.0])
                score = abs(v[0] / v[2])
                if best is None or score < best[0]:
                    best = (score, address)
            if best is not None:
                self.address, self.misses, self.backoff = best[1], 0, SEARCH_RETRY
            else:
                self.backoff = min(15.0, self.backoff * 2)
        except Exception:
            pass
        finally:
            self.searching = False

    def view(self, now, point):
        matrix = self._read()
        if matrix is not None and in_front(matrix, point, 0.9):
            self.matrix, self.misses = matrix, 0
            return matrix
        self.misses += 1
        if self.misses > 3:
            self.matrix = None
        if not self.searching and now >= self.next_search:
            self.searching = True
            self.next_search = now + self.backoff
            threading.Thread(target=self._search, args=(tuple(point),), daemon=True).start()
        return self.matrix


class Field:
    def __init__(self, reader, game_key):
        self.reader, self.game_key = reader, game_key
        self.gen = gen_of(game_key)
        self.memory = Memory(reader)
        self.camera = Camera(self.memory, self.gen)
        self.position_address = None
        self.probe_at = 0.0
        self.history = []
        self.yaw = 0.0
        self.gender = None
        self.gender_at = 0.0
        self.riding = False
        self.ride_at = 0.0
        self.zone = None
        self.lock = threading.Lock()

    def close(self):
        self.memory.close()

    def _gen7_position(self, now):
        zone_address = (self.reader.game or {}).get("pos", (None,))[0]
        if self.position_address is not None:
            return self.position_address
        known = GEN7_POS.get(zone_address)
        if known is not None:
            self.position_address = known
            return known
        matrix = self.camera.matrix
        if matrix is None or zone_address is None or now < self.probe_at:
            return None
        self.probe_at = now + 3.0
        start = (zone_address & ~3) - 0x400
        data = self.reader.rpc.read(start, 0x1000)
        if not data:
            return None
        values = numpy.frombuffer(data, dtype="<f4").astype(float)
        for k in range(len(values) - 2):
            point = values[k:k + 3]
            if not _finite(point) or abs(point[0]) < 1.0 or abs(point[2]) < 1.0:
                continue
            if in_front(matrix, point, 0.12):
                self.position_address = start + 4 * k
                return self.position_address
        return None

    def _raw_position(self, now):
        game = self.reader.game or {}
        pos = game.get("pos")
        if not pos:
            return None
        zone = self.reader.rpc.read(pos[0], 2)
        if not zone:
            return None
        address = pos[1] if self.gen == 6 else self._gen7_position(now)
        if address is None:
            return struct.unpack("<H", zone)[0], None
        data = self.reader.rpc.read(address, 12)
        if not data:
            return None
        point = struct.unpack("<3f", data)
        if not _finite(point):
            return struct.unpack("<H", zone)[0], None
        return struct.unpack("<H", zone)[0], point

    def _gender(self, now):
        if now >= self.gender_at:
            self.gender_at = now + 10.0
            me = (self.reader.game or {}).get("me")
            data = self.reader.rpc.read(me + 5, 1) if me else None
            if data:
                self.gender = data[0] & 1
        return self.gender

    def _ride(self, now):
        if self.gen != 7 or now < self.ride_at:
            return self.riding
        self.ride_at = now + 0.25
        address = GEN7_RIDE.get((self.reader.game or {}).get("pos", (None,))[0])
        data = self.reader.rpc.read(address, 4) if address else None
        if data:
            self.riding = struct.unpack("<I", data)[0] == 1
        return self.riding

    def _motion(self, now, point):
        self.history.append((now, point[0], point[2]))
        while len(self.history) > 2 and self.history[0][0] < now - 0.35:
            self.history.pop(0)
        start = self.history[0]
        span = now - start[0]
        dx, dz = point[0] - start[1], point[2] - start[2]
        distance = math.hypot(dx, dz)
        if span < 0.05:
            return 0.0
        if distance > 0.5:
            self.yaw = math.atan2(dx, dz)
        return distance / span

    def place(self, now):
        with self.lock:
            raw = self._raw_position(now)
            if raw is None:
                return None
            zone, point = raw
            if zone != self.zone:
                self.zone = zone
                self.camera.reset()
                self.history = []
            if point is None:
                if self.gen == 7 and self.camera.matrix is None:
                    self._seed_camera(now)
                return None
            matrix = self.camera.view(now, point)
            if matrix is None:
                return None
            speed = self._motion(now, point)
            if self._ride(now):
                gait = 4
            else:
                gait = 2 if speed > RIDE_SPEED[self.gen] else 1 if speed > RUN_SPEED[self.gen] else 0
            return {"zone": zone, "point": point, "yaw": self.yaw, "gait": gait, "moving": speed > 1.0,
                    "gender": self._gender(now), "view": matrix, "gen": self.gen}

    def _seed_camera(self, now):
        if self.camera.searching or now < self.camera.next_search:
            return
        self.camera.searching = True
        self.camera.next_search = now + SEARCH_RETRY

        def run():
            try:
                low, high = HEAPS[self.gen]
                values = self.memory.floats(low, high)
                count = len(values) - 12
                with numpy.errstate(all="ignore"):
                    first = values[:count]
                    keep = ((values[1:count + 1] == 0) & (numpy.abs(first * first + values[2:count + 2] ** 2 - 1) < 1e-3)
                            & (values[5:count + 5] > 0.3) & (values[5:count + 5] < 0.99))
                for k in numpy.arange(count)[keep]:
                    matrix = values[k:k + 12].reshape(3, 4).astype(float)
                    if _view_ok(matrix) and abs(matrix[2, 3]) > 1000:
                        self.camera.matrix = matrix
                        break
            except Exception:
                pass
            finally:
                self.camera.searching = False

        threading.Thread(target=run, daemon=True).start()


def encode(place):
    gen = place["gen"]
    unit = UNIT[gen]
    x, h, z = place["point"]
    face = 1 + int(round(place["yaw"] / (math.pi / 4))) % 8
    gender = 2 if place.get("gender") == 1 else 1
    look = gender | ((int(round(h / unit)) & 0xFFF) << 4)
    return int(round(x / unit)), int(round(z / unit)), (look, face, place["gait"])


def decode(gen, partner, fallback_height):
    unit = UNIT[gen]
    look = partner.get("look") or 0
    raw = (look >> 4) & 0xFFF
    height = (raw - 0x1000 if raw & 0x800 else raw) * unit if look else fallback_height
    face = partner.get("face") or 0
    yaw = (face - 1) * math.pi / 4 if 1 <= face <= 8 else None
    return partner["x"] * unit, height, partner["y"] * unit, yaw, 1 if look & 3 == 2 else 0


def project(view, gen, point, width=400, height=240):
    v = view @ numpy.array([point[0], point[1], point[2], 1.0])
    if v[2] > -1.0:
        return None
    focal = 1.0 / math.tan(FOVY[gen] / 2)
    sx = width / 2 + focal * (height / 2) * v[0] / -v[2]
    sy = height / 2 - focal * (height / 2) * v[1] / -v[2]
    return sx, sy, focal * (height / 2) / -v[2]
