import re
import struct
from bw2_coop_actor import (BW2_REVISIONS, GAME_SYSTEM, IDLE_ANIMATION,
                            NATIVE_ANIMATIONS, RUN_ANIMATION, WALK_ANIMATION)
from bw2_coop_rom import FIELD_MARKER
import time

import engine
import gen5_maps
from games import GAMES, DETECT_ORDER, NUM_SLOTS
from azahar_moves import battle_moves

NDS_RAM = 0x02000000
NDS_RAM_SIZE = 0x400000
CLOCK_PAT = re.compile(rb"(([\x14-\x1e])\0\0\0([\x01-\x0c])\0\0\0([\x01-\x1f])\0\0\0[\x00-\x06]\0\0\0)"
                       rb"([\x00-\x17])\0\0\0[\x00-\x3b]\0\0\0[\x00-\x3b]\0\0\0\1", re.S)
TITLE_NDS = 0x023FFE00
SEARCH = 0x2000
BATTLE_VIEW5 = b"btlv_core.c\x00"
BATTLE_TEXT5_OFFSET = 0xC4
BATTLE_TEXT5_MAGIC = 0xB6F8D2EC
BATTLE_TEXT5_CAPACITY = 0x300
SEND_OUT5_FR = re.compile(r"^(?:(?:un|une) )?(.+?) (?:va être|est|sont) envoyée?s? par\b", re.I)

DEX_REL = {"POKEMON D": (0x1244, 4, 493), "POKEMON P": (0x1244, 4, 493), "POKEMON PL": (0x1288, 4, 493),
           "POKEMON HG": (0x1220, 4, 493), "POKEMON SS": (0x1220, 4, 493),
           "POKEMON B": (0x87F8, 8, 649), "POKEMON W": (0x87F8, 8, 649), "POKEMON B2": (0x85F8, 8, 649), "POKEMON W2": (0x85F8, 8, 649)}
NDS_KEYS = [k for k in DETECT_ORDER if GAMES.get(k, {}).get("gen") in (4, 5)]


class _NdsView:

    def __init__(self, reader):
        self.r = reader

    def read_u32(self, a):
        return self.r.pm.read_uint(self.r.host(a))

    def read_u16(self, a):
        return self.r.pm.read_ushort(self.r.host(a))

    def read_bytes(self, a, n):
        return self.r.pm.read_bytes(self.r.host(a), n)


NOP = b"\xc0\x46"
EXP_REGION = (0x02190000, 0x02260000)
EXP_CODE = {
    4: ((re.compile(rb"[\x32\x33]\x28\x02\xd1\x00\x98\x40\x1c\x00\x90", re.S), ((2, NOP), (6, b"\x01\x20"))),
        (re.compile(rb"\x06\x21\x00\x22\x06\x1c....\x00\x04\x00\x0c\x01\x21\x05\x22....[\x32\x33]\x28\x11\xd0", re.S),
         ((0, b"\x4c\x21"), (14, b"\x00\x28\x15\xd0" + NOP * 4))),
        (re.compile(rb"[\x32\x33]\x28\x06\xd1.\x98\xa0\x30", re.S), ((2, NOP),))),
    5: ((re.compile(rb"\xd8\x28\x02\xd1\x78\x1c\x00\x04\x07\x0c", re.S), ((2, NOP), (4, b"\x01\x20"))),
        (re.compile(rb"\x30\x1c....\xd8\x28\x02\xd1\x0c\x20\x60\x43\x2f\x50", re.S),
         ((0, b"\x3f\x20\xe0\x40\xc0\x07\x03\xd0" + NOP),))),
}


class NdsReader:
    exp_sites = None
    exp_mask = 0x3F

    def _hatched_mask(self, party):
        import save_editor as SE
        size, mask = self.game["slot_size"], 0x3F
        for i in range(min(self.u32(party - 4), NUM_SLOTS)):
            head, blk, _ = SE.pk45_unpack(bytes(self.pm.read_bytes(self.host(party + i * size), 136)))
            if sum(sum(struct.unpack("<16H", blk[c])) for c in "ABCD") & 0xFFFF != struct.unpack_from("<H", head, 6)[0]:
                return self.exp_mask
            if struct.unpack_from("<I", blk["B"], 0x10)[0] >> 30 & 1:
                mask &= ~(1 << i)
        return mask

    def exp_all(self, on, party=None):
        pm = self.mem.pm
        if on and self.gen == 5 and party:
            self.exp_mask = self._hatched_mask(party)
        if self.exp_sites:
            cur = [pm.read_bytes(self.host(a), len(new)) for a, old, new in self.exp_sites]
            if all(c in (old, new) for c, (a, old, new) in zip(cur, self.exp_sites)):
                if self.gen == 5:
                    a, old, new = self.exp_sites[-1]
                    self.exp_sites[-1] = (a, old, bytes([self.exp_mask]) + new[1:])
                for c, (a, old, new) in zip(cur, self.exp_sites):
                    want = new if on else old
                    if c != want:
                        pm.write_bytes(self.host(a), want, len(want))
                return True
            self.exp_sites = None
        if not on:
            return True
        data = pm.read_bytes(self.host(EXP_REGION[0]), EXP_REGION[1] - EXP_REGION[0])
        sites = []
        for rx, edits in EXP_CODE[self.gen]:
            hits = [m.start() for m in rx.finditer(data)]
            if len(hits) != 1:
                return False
            for off, new in edits:
                o = hits[0] + off
                if self.gen == 5 and len(new) == 10:
                    new = bytes([self.exp_mask]) + new[1:]
                sites.append((EXP_REGION[0] + o, data[o:o + len(new)], new))
        self.exp_sites = sites
        for a, _, new in sites:
            pm.write_bytes(self.host(a), new, len(new))
        return True

    def __init__(self, mem, base, key):
        self.mem = mem
        self.pm = mem.pm
        self.base = base
        self.key = key
        self.game = GAMES[key]
        self.gen = self.game["gen"]
        self.ptr_addr = None
        self.delta = None
        self.empty_found = False
        self.last_recheck = 0.0
        self.live_hp = {}
        self.live_alias = {}
        self.live_miss = {}
        self.live_scan_at = 0.0
        self.coop_revision = None
        self.coop_system_address = None
        self.coop_system_scan_at = 0.0
        self.dialogue5_core = None
        self.dialogue5_scan_at = 0.0
        self.dialogue5_delay = 0.3
        self.dialogue5_last = None
        self.announced5 = set()
        self.field5 = set()
        self._view = _NdsView(self)

    def host(self, nds_addr):
        return self.base + (nds_addr - NDS_RAM)

    @staticmethod
    def in_ram(a):
        return NDS_RAM <= a < NDS_RAM + NDS_RAM_SIZE

    def u32(self, nds_addr):
        return self.pm.read_uint(self.host(nds_addr))

    @staticmethod
    def find_main_ram(mem):
        for region, size in mem._big_readable_regions():
            if size < NDS_RAM_SIZE:
                continue
            try:
                title = mem.pm.read_bytes(region + (TITLE_NDS - NDS_RAM), 12).split(b"\0")[0].rstrip(b" ")
            except Exception:
                continue
            key = next((k for k in NDS_KEYS if title == k.encode()), None)
            if key is not None:
                return region, key
        return None

    @classmethod
    def locate(cls, mem, found=None):
        found = found or cls.find_main_ram(mem)
        if found is None:
            return None
        r = cls(mem, *found)
        if r.gen == 4:
            r.ptr_addr = r._search(r.game["pointer_addr"], lambda value, a: value + r.game["player_offset"])
            return r if r.ptr_addr is not None else None
        doc = r.game["addrs"]["player"]
        hit = r._search(doc, lambda value, a: a)
        if hit is None:
            return None
        r.delta = hit - doc
        return r

    def _search(self, center, party_of, allow_empty=True):
        lo = center - SEARCH
        try:
            words = struct.unpack(f"<{2 * SEARCH // 4}I", self.pm.read_bytes(self.host(lo), 2 * SEARCH))
        except Exception:
            return None
        order = sorted(range(len(words)), key=lambda i: abs(lo + 4 * i - center))
        for empty in (False, True) if allow_empty and self.gen == 4 else (False,):
            for i in order:
                party = party_of(words[i], lo + 4 * i)
                if self._party_at(party, empty) and self._save_data_plausible(party, empty):
                    self.empty_found = empty
                    return lo + 4 * i
        return None

    def _recheck_full(self, ptr):
        now = time.time()
        if now - self.last_recheck < 3:
            return False
        self.last_recheck = now
        if self.gen == 4:
            hit = self._search(self.game["pointer_addr"], lambda value, a: value + self.game["player_offset"], False)
            if hit is None or hit == self.ptr_addr:
                return False
            self.ptr_addr = hit
        else:
            doc = self.game["addrs"]["player"]
            hit = self._search(doc, lambda value, a: a, False)
            if hit is None or hit - doc == self.delta:
                return False
            self.delta = hit - doc
        self.empty_found = False
        return True

    def _party_at(self, party, empty=False):
        if not self.in_ram(party):
            return False
        try:
            count = self.u32(party - 4)
            if empty:
                empty_slot = not any(self.pm.read_bytes(self.host(party), self.game["slot_size"]))
                return count == 0 and empty_slot and self.read_location(party) is not None
        except Exception:
            return False
        if not 1 <= count <= NUM_SLOTS:
            return False
        mon = self.decode(party)
        return mon is not None and mon["hpMax"] is not None and mon["level"] is not None

    def save_addr(self, party, field):
        if self.gen == 4:
            off = self.game.get("live_offsets", {}).get(field)
        else:
            addrs = self.game["addrs"]
            off = addrs[field] - addrs["player"] if field in addrs else None
        return None if off is None else party + off

    def player_gender(self, party):
        if self.gen == 4:
            money = self.save_addr(party, "money")
            address = None if money is None else money + 4
        else:
            address = party + 0x619
        if address is None:
            return None
        try:
            value = self.pm.read_bytes(self.host(address), 1)[0]
        except Exception:
            return None
        return value if value in (0, 1) else None

    def _save_data_plausible(self, party, empty=False):
        try:
            money = self.save_addr(party, "money")
            if money is not None and not (1 if empty else 0) <= self.u32(money) <= 999999:
                return False
            for pocket in ("bag_items", "bag_balls", "bag_medicine"):
                a = self.save_addr(party, pocket)
                if a is None:
                    continue
                item, qty = struct.unpack("<HH", self.pm.read_bytes(self.host(a), 4))
                if item > 700 or qty > 999 or (item == 0) != (qty == 0):
                    return False
        except Exception:
            return False
        return True

    def catch_info(self, party):
        balls = None
        try:
            if self.gen == 4:
                a, n = self.save_addr(party, "bag_balls"), (24 if self.key in ("POKEMON HG", "POKEMON SS") else 15)
            else:
                a, n = self.save_addr(party, "bag_items"), 310
            if a is not None:
                raw = self.pm.read_bytes(self.host(a), 4 * n)
                balls = []
                for it, q in struct.iter_unpack("<HH", raw):
                    if it and q and q <= 999 and (it <= 16 or 492 <= it <= 500 or it == 576):
                        balls.append([it, q])
        except Exception:
            balls = None
        owned = None
        rel = DEX_REL.get(self.key)
        if rel:
            try:
                o = party + rel[0]
                if self.u32(o) == 0xBEEFCAFE:
                    bits = self.pm.read_bytes(self.host(o + rel[1]), (rel[2] + 7) // 8)
                    owned = {n for n in range(1, rel[2] + 1) if bits[(n - 1) >> 3] >> ((n - 1) & 7) & 1}
            except Exception:
                owned = None
        return balls, owned

    def read_location(self, party):
        offs = self.game.get("location_offsets")
        if not offs:
            return None
        try:
            zone = self.pm.read_ushort(self.host(party + offs["zone"]))
            x = self.pm.read_ushort(self.host(party + offs["x"]))
            y = self.pm.read_ushort(self.host(party + offs["y"]))
        except Exception:
            return None
        if not 2 <= zone < self.game.get("zone_count", 0xFFFF) or x >= 0x2000 or y >= 0x2000:
            return None
        return {"zone": zone, "x": x, "y": y}

    def read_coop_pose(self):
        field = self.read_coop_field()
        return field[2] if field else None

    def _find_coop_system(self, revision):
        now = time.monotonic()
        if now < self.coop_system_scan_at:
            return None
        self.coop_system_scan_at = now + 0.5
        ram = self.pm.read_bytes(self.base, NDS_RAM_SIZE)

        def word(address):
            if NDS_RAM <= address <= NDS_RAM + NDS_RAM_SIZE - 4:
                return struct.unpack_from("<I", ram, address - NDS_RAM)[0]
            return 0

        candidates = {}
        for address in range(revision.field_bss, revision.field_bss + revision.field_bss_size, 4):
            system = word(address)
            if system % 4 or not self.in_ram(system):
                continue
            field = word(system + 0x14)
            if (field % 4 or not self.in_ram(field) or word(system + 0x20) != field
                    or word(field + 4) != system or word(field + 0xD4) != 3):
                continue
            game = word(field + 8)
            if not self.in_ram(game) or word(system + 0x1C) != game:
                continue
            zone = word(field + 0xE8)
            player = word(field + 0x94)
            core = word(player + 4)
            actor = word(core + 0x1C)
            if (2 <= zone < self.game["zone_count"] and word(player) == field and word(core + 8) == field
                    and word(actor) & 1 and word(actor + 8) & 0xFFFF == 0xFF):
                candidates.setdefault(system, address)
        if len(candidates) != 1:
            return None
        return next(iter(candidates.values()))

    def read_coop_field(self):
        revision = self.coop_revision or BW2_REVISIONS.get(self.key)
        if revision is None:
            return None

        def read(address, size):
            if not self.in_ram(address) or not self.in_ram(address + size - 1):
                raise ValueError("Invalid DS address")
            return self.pm.read_bytes(self.host(address), size)

        def word(address):
            return struct.unpack("<I", read(address, 4))[0]

        try:
            if read(0x023FFE0C, 4) != revision.code:
                return None
            if read(revision.field_marker, len(FIELD_MARKER)) != FIELD_MARKER:
                return None
            if revision.code == BW2_REVISIONS[self.key].code:
                self.coop_system_address = GAME_SYSTEM
            elif self.coop_system_address is None:
                self.coop_system_address = self._find_coop_system(revision)
            if self.coop_system_address is None:
                return None
            system = word(self.coop_system_address)
            field = word(system + 0x14) if self.in_ram(system) and system % 4 == 0 else 0
            if (not self.in_ram(field) or field % 4
                    or word(system + 0x20) != field or word(field + 4) != system):
                self.coop_system_address = None
                return None
            zone = word(field + 0xE8)
            if not 2 <= zone < self.game["zone_count"] or word(field + 0xD4) != 3:
                return None
            player = word(field + 0x94)
            core = word(player + 4)
            if word(player) != field or word(core + 8) != field:
                return None
            actor = word(core + 0x1C)
            state = read(actor, 0x50)
            if (struct.unpack_from("<I", state)[0] & 1 == 0
                    or struct.unpack_from("<H", state, 8)[0] != 0xFF):
                return None
            facing = struct.unpack_from("<H", state, 0x18)[0]
            x, height, z = struct.unpack_from("<3i", state, 0x44)
            if (facing > 3 or not 0 <= x < (0x2000 << 16)
                    or not 0 <= z < (0x2000 << 16) or not -(0x2000 << 16) <= height < (0x2000 << 16)):
                return None
            if word(system + 0x14) != field or word(field + 0xE8) != zone or word(core + 0x1C) != actor:
                return None
            action, _, native_gait = struct.unpack_from("<3H", state, 0x26)
            gait = IDLE_ANIMATION
            if 0x58 <= action <= 0x5B or native_gait == NATIVE_ANIMATIONS[RUN_ANIMATION]:
                gait = RUN_ANIMATION
            elif 0x04 <= action <= 0x17:
                gait = WALK_ANIMATION
            return field, actor, {"zone": zone, "x": x, "height": height, "z": z, "facing": facing, "gait": gait}
        except Exception:
            return None

    def decode(self, nds_addr):
        return engine.decode_pokemon(self._view, nds_addr, self.gen)

    def read_party(self, party):
        count = self.u32(party - 4)
        if not 0 <= count <= NUM_SLOTS:
            return None
        mons = []
        for i in range(count):
            mon = self.decode(party + i * self.game["slot_size"])
            if mon is None or mon["hpMax"] is None or mon["level"] is None:
                return None
            mons.append(mon)
        return mons

    def boxed_matches(self, party, targets):
        from save_editor import decode_pk45
        if not targets:
            return set()
        if not isinstance(party, int) or "box_offset" not in self.game:
            return None
        start = party + self.game["box_offset"]
        stride = self.game["box_stride"]
        size = self.game["box_count"] * stride
        if not self.in_ram(start) or not self.in_ram(start + size - 1):
            return None
        try:
            if not self._party_at(party) or not self._save_data_plausible(party):
                return None
            data = self.pm.read_bytes(self.host(start), size)
        except Exception:
            return None
        if not data or len(data) != size:
            return None
        found = set()
        for box in range(0, size, stride):
            for pos in range(box, box + 30 * 136, 136):
                pid = struct.unpack_from("<I", data, pos)[0]
                if pid not in targets:
                    continue
                mon = decode_pk45(data[pos:pos + 136], self.gen)
                if not mon or mon["bad"]:
                    return None
                if mon["species"] == targets[pid] and not mon["egg"]:
                    found.add(pid)
        return found

    def _battle_state(self, ptr):
        g = self.game
        if self.gen == 4:
            in_battle = self.u32(ptr + g["battle_flag_offset"]) != 0 if "battle_flag_offset" in g else None
            enemy_ptr = self.u32(ptr + g["enemy_ptr_offset"])
            enemy = enemy_ptr + g["enemy_sub_offset"] if self.in_ram(enemy_ptr) else None
            return in_battle, enemy
        in_battle = None
        if "battle_flag_addr" in g:
            flag = self.u32(g["battle_flag_addr"])
            in_battle = flag == 1 if flag in (0, 1) else None
        return in_battle, g["addrs"]["trainer"] + self.delta

    def heal_party(self, party, pp_of):
        import save_editor as SE
        size = self.game["slot_size"]
        count = self.u32(party - 4)
        if not 1 <= count <= NUM_SLOTS:
            return False, "Équipe non localisée"
        for i in range(count):
            a = self.host(party + i * size)
            raw = bytes(self.pm.read_bytes(a, size))
            head, blk, extra = SE.pk45_unpack(raw)
            if SE.pk45_pack(head, blk, extra) != raw or len(extra) < 10:
                return False, "Équipe illisible"
            b = blk["B"]
            for k in range(4):
                mv = struct.unpack_from("<H", b, 2 * k)[0]
                base = pp_of(mv) if mv else 0
                if base:
                    b[8 + k] = min(255, base + base * b[0xC + k] // 5)
            struct.pack_into("<I", extra, 0, 0)
            extra[6:8] = extra[8:10]
            new = SE.pk45_pack(head, blk, extra)
            if new != raw:
                self.pm.write_bytes(a, new, len(new))
        return True, None

    def faint_party(self, party, identities):
        import save_editor as SE
        size = self.game["slot_size"]
        count = self.u32(party - 4)
        if not 1 <= count <= NUM_SLOTS:
            return set()
        done = set()
        slots = []
        for i in range(count):
            a = self.host(party + i * size)
            raw = bytes(self.pm.read_bytes(a, size))
            slots.append((a, raw, f"p{struct.unpack_from('<I', raw, 0)[0]}"))
        seen = [identity for _, _, identity in slots]
        for a, raw, identity in slots:
            if identity not in identities or seen.count(identity) > 1:
                continue
            head, blk, extra = SE.pk45_unpack(raw)
            if SE.pk45_pack(head, blk, extra) != raw or len(extra) < 10 or extra[6:8] == b"\0\0":
                continue
            struct.pack_into("<I", extra, 0, 0)
            extra[6:8] = b"\0\0"
            new = SE.pk45_pack(head, blk, extra)
            self.pm.write_bytes(a, new, len(new))
            done.add(identity)
        return done

    def trainer_candidates(self):
        if self.gen != 5:
            return []
        lo, size = 0x02200000, 0x100000
        try:
            data = self.pm.read_bytes(self.host(lo), size)
        except Exception:
            return []
        out = []
        p = data.find(b"btl_setup.c\x00")
        while p != -1:
            for o in range((p + 15) & ~3, min(p + 0x40, size - 0x18), 4):
                tid, cls, ai = struct.unpack_from("<III", data, o)
                ptr = struct.unpack_from("<I", data, o + 0x14)[0]
                if not (0 < tid < 1000 and cls < 256 and ai < 0x10000 and lo <= ptr < lo + size - 8):
                    continue
                if struct.unpack_from("<I", data, ptr - lo + 4)[0] != 0xB6F8D2EC:
                    continue
                if (tid, cls) not in out:
                    out.append((tid, cls))
                break
            p = data.find(b"btl_setup.c\x00", p + 1)
        return out

    def game_clock(self):
        a = getattr(self, "clock_addr", None)
        if a is not None:
            try:
                v = struct.unpack("<11I", self.pm.read_bytes(self.host(a), 44))
            except Exception:
                v = None
            if v and 20 <= v[0] <= 30 and 1 <= v[1] <= 12 and v[4] <= 23 and v[0:4] == v[7:11]:
                return v[1], v[4]
            self.clock_addr = None
        now = time.time()
        if now - getattr(self, "clock_scan_at", 0.0) < 10:
            return None
        self.clock_scan_at = now
        try:
            ram = self.pm.read_bytes(self.host(NDS_RAM), NDS_RAM_SIZE)
        except Exception:
            return None
        for m in CLOCK_PAT.finditer(ram):
            if m.start() % 4 == 0:
                self.clock_addr = NDS_RAM + m.start()
                return m.group(3)[0], m.group(5)[0]
        return None

    def _second_wild4(self, enemy):
        try:
            kind, _, first, _, other = struct.unpack("<5I", self.pm.read_bytes(self.host(enemy - self.game["enemy_sub_offset"]), 20))
            if first != enemy - 8 or kind & 1 or not kind & 8 or not self.in_ram(other):
                return []
            return self.read_party(other + 8) or []
        except Exception:
            return []

    def _is_wild4(self, opponents, party_addr):
        money = self.save_addr(party_addr, "money") if party_addr else None
        if money is None or not 1 <= len(opponents) <= 2 or any(None in m["ot"] for m in opponents):
            return None
        try:
            me = struct.unpack("<HH", self.pm.read_bytes(self.host(money - 4), 4))
        except Exception:
            return None
        return all(m["ot"] == me for m in opponents)

    def is_wild(self, opponents, party_addr=None):
        if self.gen == 4 and opponents:
            return self._is_wild4(opponents, party_addr)
        if self.gen != 5 or not opponents or "wild" not in self.game["addrs"]:
            return None
        try:
            m = self.decode(self.game["addrs"]["wild"] + self.delta)
        except Exception:
            return None
        if not m or m.get("pid") is None or not m.get("species"):
            return None
        return m["pid"] == opponents[0].get("pid") or (len(opponents) == 2 and m["pid"] == opponents[1].get("pid")
                                                         and opponents[0].get("ot") == m.get("ot"))

    def snapshot(self):
        if self.gen == 4:
            ptr = self.u32(self.ptr_addr)
            if not self.in_ram(ptr):
                return None
            party_addr = ptr + self.game["player_offset"]
        else:
            ptr = None
            party_addr = self.game["addrs"]["player"] + self.delta
        party = self.read_party(party_addr)
        if party == [] and self.empty_found and self._recheck_full(ptr):
            return self.snapshot()
        if party is None or (not party and (self.gen == 5 or self.read_location(party_addr) is None)):
            return None
        in_battle, enemy = self._battle_state(ptr)
        opponents = []
        if (in_battle or in_battle is None) and enemy is not None:
            opponents = self.read_party(enemy) or []
            if self.gen == 4 and len(opponents) == 1:
                opponents += self._second_wild4(enemy)
        if in_battle is None:
            in_battle = bool(opponents)
        if opponents and self.gen == 5:
            self._apply_live_hp5(enemy, opponents, party_addr, party)
            slot_count = self._mark_active5(party_addr, enemy, opponents)
            self._mark_mine5(party_addr, party)
            if self.is_wild(opponents, party_addr) is not True:
                self._mark_announced5(enemy, opponents, slot_count)
        elif opponents and self.gen == 4:
            self._apply_live_hp4(opponents + [m for m in party if m and m.get("pid")])
        elif not opponents:
            self.live_hp = {}
            self.live_alias = {}
            self.live_miss = {}
            self.dialogue5_core = None
            self.dialogue5_scan_at = 0.0
            self.dialogue5_delay = 0.3
            self.dialogue5_last = None
            self.announced5.clear()
            self.field5.clear()
        return party_addr, party, opponents, in_battle

    @staticmethod
    def _status5(head):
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

    def _live_at(self, bpp, pp, mon):
        try:
            head = self.pm.read_bytes(self.host(bpp), 0x13C)
        except Exception:
            return None
        ptr, sp, mx, hp = struct.unpack_from("<I", head, 0)[0], *struct.unpack_from("<HHH", head, 0xC)
        if ptr not in (pp, self.live_alias.get(pp)) or sp != mon["species"] or mx != mon["hpMax"] or hp > mx:
            return None
        return hp, self._status5(head), battle_moves(head, 0x104, with_max=True), self._stages5(head)

    @staticmethod
    def _stages5(b):
        if len(b) < 0x103:
            return None
        r = b[0xFC:0x103]
        sg = [r[0] - 6, r[1] - 6, r[4] - 6, r[2] - 6, r[3] - 6, r[5] - 6, r[6] - 6]
        return sg if all(-6 <= x <= 6 for x in sg) else None

    @staticmethod
    def _find_bpp5(ram, ptr, mon):
        needle = struct.pack("<I", ptr)
        i = ram.find(needle)
        while i != -1:
            if i % 4 == 0 and i + 0x13C <= len(ram):
                sp, mx, hp = struct.unpack_from("<HHH", ram, i + 0xC)
                if sp == mon["species"] and mx == mon["hpMax"] and hp <= mx:
                    return i
            i = ram.find(needle, i + 1)
        return None

    def _live_at4(self, base, mon):
        try:
            b = self.pm.read_bytes(self.host(base), 0x70)
        except Exception:
            return None
        sp = struct.unpack_from("<H", b, 0)[0]
        hp, mx = struct.unpack_from("<iI", b, 0x4C)
        pid, status = struct.unpack_from("<II", b, 0x68)
        if sp != mon["species"] or mx != mon["hpMax"] or pid != mon["pid"] or not 0 <= hp <= mx:
            return None
        sg = [x - 6 for x in b[0x19:0x20]]
        return hp, status, self._moves4(b), sg if all(-6 <= x <= 6 for x in sg) else None

    @staticmethod
    def _moves4(b):
        moves = list(struct.unpack_from("<4H", b, 0x0C))
        pp = list(b[0x2C:0x30])
        if not moves[0] or any(m > 467 or p > 64 or (m == 0 and p) for m, p in zip(moves, pp)):
            return None
        return moves, pp

    @staticmethod
    def _put4(mon, got):
        mon["hpCur"], mon["status"] = got[0], got[1] & 0xFF
        if got[2]:
            mon["moves"], mon["pp"] = got[2]
        if got[3] is not None:
            mon["stages"] = got[3]

    def _apply_live_hp4(self, opponents):
        missing = []
        for mon in opponents:
            base = self.live_hp.get(mon["pid"])
            got = self._live_at4(base, mon) if base else None
            if got is None:
                missing.append(mon)
            else:
                self._put4(mon, got)
                mon["active"] = True
        if not missing:
            return
        missing = [mon for mon in missing if self.live_miss.get(mon["pid"], 0) < 3]
        if not missing:
            return
        now = time.time()
        if now - self.live_scan_at < 1.0:
            return
        self.live_scan_at = now
        try:
            ram = self.pm.read_bytes(self.host(NDS_RAM), NDS_RAM_SIZE)
        except Exception:
            return
        for mon in missing:
            needle = struct.pack("<I", mon["pid"])
            i = ram.find(needle)
            while i != -1:
                base = i - 0x68
                if base >= 0 and base % 4 == 0:
                    got = self._live_at4(NDS_RAM + base, mon)
                    if got is not None:
                        self.live_hp[mon["pid"]] = NDS_RAM + base
                        self._put4(mon, got)
                        mon["active"] = True
                        self.live_miss.pop(mon["pid"], None)
                        break
                i = ram.find(needle, i + 1)
            else:
                self.live_miss[mon["pid"]] = self.live_miss.get(mon["pid"], 0) + 1

    @staticmethod
    def _put5(mon, got):
        mon["hpCur"], mon["status"] = got[0], got[1]
        if got[2]:
            mon["moves"], mon["pp"], mon["ppMaxMoves"] = got[2]
        if got[3] is not None:
            mon["stages"] = got[3]

    def _battle_slots5(self, party_addr, mine=False):
        if self.key in ("POKEMON B2", "POKEMON W2"):
            table_offset, style_offset = 0x38F80, 0x76978
        else:
            table_offset, style_offset = 0x34E84, 0x71944
        try:
            table = self.pm.read_bytes(self.host(party_addr + table_offset), 6 * 0x1C)
            style = self.pm.read_bytes(self.host(party_addr + style_offset), 1)[0]
        except Exception:
            return []
        groups = 0
        for offset in range(0x18, len(table), 0x1C):
            if struct.unpack_from("<I", table, offset)[0] == 0:
                break
            groups += 1
        if groups == 2 and style <= 3:
            return struct.unpack_from("<3I", table, 0 if mine else 0x1C)[:min(3, style + 1)]
        if groups in (4, 6):
            return [struct.unpack_from("<I", table, group * 0x1C)[0] for group in range(0 if mine else 1, groups, 2)]
        return []

    def _mark_mine5(self, party_addr, party):
        for bpp in self._battle_slots5(party_addr, mine=True):
            try:
                pp = self.u32(bpp) if self.in_ram(bpp) and bpp % 4 == 0 else 0
                mon = self.decode(pp) if self.in_ram(pp) and pp % 4 == 0 else None
            except Exception:
                continue
            matches = [m for m in party if m and mon and all(m.get(k) == mon.get(k) for k in ("pid", "ot", "hpMax"))]
            if len(matches) == 1:
                matches[0]["active"] = True

    def _mark_active5(self, party_addr, enemy, opponents):
        size = self.game["slot_size"]
        slots = {enemy + i * size: mon for i, mon in enumerate(opponents)}
        active_slots = self._battle_slots5(party_addr)
        for bpp in active_slots:
            if not self.in_ram(bpp) or bpp % 4:
                continue
            try:
                pp = self.u32(bpp)
            except Exception:
                continue
            if not self.in_ram(pp) or pp % 4:
                continue
            mon = slots.get(pp)
            new_foe = False
            if mon is None:
                try:
                    decoded = self.decode(pp)
                except Exception:
                    continue
                if not decoded or not decoded.get("hpMax") or not decoded.get("level"):
                    continue
                matches = [m for m in opponents if all(m.get(k) == decoded.get(k) for k in ("pid", "ot", "species", "hpMax"))]
                if len(matches) > 1:
                    continue
                new_foe = not matches
                mon = matches[0] if matches else decoded
            got = self._live_at(bpp, pp, mon)
            if got is not None:
                self._put5(mon, got)
                mon["active"] = True
                if new_foe:
                    opponents.append(mon)
        return len(active_slots)

    def _dialogue_from_core5(self, core):
        try:
            if self.pm.read_bytes(self.host(core), len(BATTLE_VIEW5)) != BATTLE_VIEW5:
                return None
            ptr = self.u32(core + BATTLE_TEXT5_OFFSET)
            if not self.in_ram(ptr) or ptr % 4:
                return None
            capacity, length, magic = struct.unpack("<HHI", self.pm.read_bytes(self.host(ptr), 8))
            if capacity != BATTLE_TEXT5_CAPACITY or magic != BATTLE_TEXT5_MAGIC or length >= capacity:
                return None
            units = struct.unpack(f"<{length + 1}H", self.pm.read_bytes(self.host(ptr + 8), 2 * (length + 1)))
        except Exception:
            return None
        if units[-1] != 0xFFFF:
            return None
        text = []
        i = 0
        while i < length:
            unit = units[i]
            if unit == 0xF000:
                if i + 2 >= length:
                    return None
                i += 3 + units[i + 2]
            else:
                text.append(" " if unit == 0xFFFE else chr(unit))
                i += 1
        return " ".join("".join(text).split())

    def _battle_dialogue5(self):
        if self.dialogue5_core is not None:
            text = self._dialogue_from_core5(self.dialogue5_core)
            if text is not None:
                return text
            self.dialogue5_core = None
        now = time.monotonic()
        if now < self.dialogue5_scan_at:
            return None
        self.dialogue5_scan_at = now + self.dialogue5_delay
        self.dialogue5_delay = min(2.4, self.dialogue5_delay * 2)
        try:
            ram = self.pm.read_bytes(self.host(NDS_RAM), NDS_RAM_SIZE)
        except Exception:
            return None
        for match in re.finditer(re.escape(BATTLE_VIEW5), ram):
            if match.start() % 4:
                continue
            core = NDS_RAM + match.start()
            text = self._dialogue_from_core5(core)
            if text is not None:
                self.dialogue5_core = core
                self.dialogue5_delay = 0.3
                self.dialogue5_scan_at = now + self.dialogue5_delay
                return text
        return None

    def _mark_announced5(self, enemy, opponents, slot_count):
        send_out, action = gen5_maps.battle_dialogue_patterns(self.key)
        french_fallback = False
        if not send_out:
            try:
                french_fallback = self.pm.read_bytes(self.host(TITLE_NDS + 15), 1) == b"F"
            except Exception:
                return
            if not french_fallback:
                return
        living = {i: (m["pid"], m["species"], m["ot"]) for i, m in enumerate(opponents) if (m.get("hpCur") or 0) > 0}
        field = {identity for i, identity in living.items() if opponents[i].get("active")}
        self.announced5.intersection_update(living.values())
        self.announced5.difference_update(self.field5 - field)
        self.field5 = field

        text = self._battle_dialogue5()
        choosing_action = bool(text and (any(p.fullmatch(text) for p in action)
                                         or (french_fallback and text.casefold().startswith("que doit faire "))))
        if not text and self.dialogue5_last is None:
            return
        if text is not None and text != self.dialogue5_last and (not choosing_action or field):
            self.dialogue5_last = text
            if choosing_action:
                self.announced5 = field.copy()
            names = next((m.groups() for p in send_out if (m := p.fullmatch(text))), ())
            if french_fallback and (match := SEND_OUT5_FR.match(text)):
                names = tuple(re.sub(r"^(?:un|une) ", "", name).strip()
                              for name in re.split(r", | et ", match[1].casefold()))
            named = set()
            for name in names:
                name = name.casefold().strip()
                ids = self._match_announced5(enemy, opponents, living, name)
                bare = re.sub(r"^(?:a|an) ", "", name)
                if not ids and bare != name:
                    ids = self._match_announced5(enemy, opponents, living, bare)
                if len(ids) == 1:
                    named.add(ids[0])
            if named:
                if slot_count <= 1:
                    self.announced5.clear()
                self.announced5.update(named)
        for i, mon in enumerate(opponents):
            mon["announced"] = living.get(i) in self.announced5

    def _match_announced5(self, enemy, opponents, living, name):
        from save_editor import decode_pk45
        matches = []
        for i, identity in living.items():
            mon = opponents[i]
            species_name = (engine.SPECIES.get(mon["species"]) or ("",))[0]
            if species_name.casefold() == name:
                matches.append(identity)
                continue
            try:
                ptr = enemy + i * self.game["slot_size"]
                raw = self.pm.read_bytes(self.host(ptr), self.game["slot_size"])
                decoded = decode_pk45(raw, 5)
            except Exception:
                continue
            if decoded and decoded["pid"] == mon["pid"] and decoded["nickname"].casefold() == name:
                matches.append(identity)
        return matches

    def _apply_live_hp5(self, enemy, opponents, party_addr, party):
        size = self.game["slot_size"]
        slots = [(enemy + i * size, m) for i, m in enumerate(opponents)]
        slots += [(party_addr + i * size, m) for i, m in enumerate(party) if m]
        missing = []
        for pp, mon in slots:
            bpp = self.live_hp.get(pp)
            got = self._live_at(bpp, pp, mon) if bpp else None
            if got is None:
                if self.live_miss.get(pp, 0) < 3:
                    missing.append((pp, mon))
            else:
                self._put5(mon, got)
        if not missing:
            return
        now = time.time()
        if now - self.live_scan_at < 1.0:
            return
        self.live_scan_at = now
        try:
            ram = self.pm.read_bytes(self.host(NDS_RAM), NDS_RAM_SIZE)
        except Exception:
            return
        for pp, mon in missing:
            i = self._find_bpp5(ram, pp, mon)
            if i is None and mon.get("pid") is not None:
                pid = struct.pack("<I", mon["pid"])
                j = ram.find(pid)
                while j != -1 and i is None:
                    if j % 4 == 0 and NDS_RAM + j != pp:
                        i = self._find_bpp5(ram, NDS_RAM + j, mon)
                        if i is not None:
                            self.live_alias[pp] = NDS_RAM + j
                    j = ram.find(pid, j + 1)
            if i is None:
                self.live_miss[pp] = self.live_miss.get(pp, 0) + 1
                continue
            self.live_miss.pop(pp, None)
            self.live_hp[pp] = NDS_RAM + i
            head = ram[i:i + 0x13C]
            self._put5(mon, (struct.unpack_from("<H", head, 0x10)[0], self._status5(head),
                             battle_moves(head, 0x104, with_max=True), self._stages5(head)))
