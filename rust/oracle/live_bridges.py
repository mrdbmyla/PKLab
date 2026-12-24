import gzip
import json
import os
import random
import struct
import sys
from multiprocessing import Pool

import lupa.lua54 as lupa

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = os.path.join(ROOT, "rust", "crates", "pklab-live", "tests", "data", "live_bridges.json.gz")
ROM_SIZE = 0x80400

HARNESS = r'''
local ram, rom, frames, clock, files, hooks, counters, title = {}, {}, 0, 0, {}, {}, {}, ""
local function get(a) return ram[a] or 0 end
local function put(a, v) if known(a) then ram[a] = v & 0xFF end end
local function r16(a) a = a & ~1 return get(a) | get(a + 1) << 8 end
local function r32(a)
  local w = a & ~3
  local v = get(w) | get(w + 1) << 8 | get(w + 2) << 16 | get(w + 3) << 24
  local s = (a & 3) * 8
  return s == 0 and v or ((v >> s) | (v << (32 - s))) & 0xFFFFFFFF
end
emu = {memory = {}}
function emu:read8(a) return get(a) end
function emu:read16(a) return r16(a) end
function emu:read32(a) return r32(a) end
function emu:write8(a, v) put(a, v) end
function emu:write16(a, v) for i = 0, 1 do put(a + i, v >> (8 * i)) end end
function emu:write32(a, v) for i = 0, 3 do put(a + i, v >> (8 * i)) end end
function emu:currentFrame() return frames end
function emu:getGameCode() return title end
function emu:getGameTitle() return title end
function emu:setKeys() end
function emu:readRange(a, n) return "" end
emu.memory.wram = {}
function emu.memory.wram:read8(o) return get(0xC000 + o) end
function emu.memory.wram:write8(o, v) put(0xC000 + o, v) end
emu.memory.cart0 = {}
local cart = emu.memory.cart0
function cart:read8(o) return rom[o] or 0 end
function cart:write8(o, v) rom[o] = v & 0xFF end
function cart:read16(o) return (rom[o] or 0) | (rom[o + 1] or 0) << 8 end
function cart:write16(o, v) rom[o], rom[o + 1] = v & 0xFF, v >> 8 & 0xFF end
function cart:readRange(o, n)
  local parts = {}
  for i = o, o + n - 1, 4096 do
    local row = {}
    for j = i, math.min(i + 4095, o + n - 1) do row[#row + 1] = string.char(rom[j] or 0) end
    parts[#parts + 1] = table.concat(row)
  end
  return table.concat(parts)
end
console = {}
function console:log(text) error_log = text end
callbacks = {}
function callbacks:add(kind, f) if kind == "frame" then hooks[#hooks + 1] = f end end
canvas, image = {}, {}
os = {time = function() return math.floor(clock) end, clock = function() return clock end,
      remove = function(p) files[p] = nil end,
      rename = function(a, b) files[b], files[a] = files[a], nil end}
io = {open = function(path, mode)
  if mode == "r" or mode == "rb" or mode == nil then
    if not files[path] then return nil end
    return {read = function() return files[path] end, close = function() end}
  end
  files[path] = ""
  return {write = function(_, s) files[path] = files[path] .. s end, close = function() end}
end}
H = {}
function H.set(a, s) for i = 1, #s do ram[a + i - 1] = s:byte(i) end end
function H.rom(a, s) for i = 1, #s do rom[a + i - 1] = s:byte(i) end end
function H.title(s) title = s end
function H.counter(a) counters[#counters + 1] = a end
function H.clock(now) clock = now end
function H.ask(s) files["C:/pkmn/gen3_cheat_request.txt"] = s end
function H.frame(now)
  clock, frames = now, frames + 1
  for _, a in ipairs(counters) do emu:write32(a, r32(a) + 1 & 0xFFFFFFFF) end
  files["C:/pkmn/gen3_raw.json"], files["C:/pkmn/gen3_cheat_result.txt"] = nil, nil
  for _, f in ipairs(hooks) do pcall(f) end
  return files["C:/pkmn/gen3_raw.json"], files["C:/pkmn/gen3_cheat_result.txt"]
end
function H.dump(a, n)
  local out = {}
  for i = a, a + n - 1 do out[#out + 1] = string.char(get(i)) end
  return table.concat(out)
end
function H.romdump(n) return cart:readRange(0, n) end
'''
KNOWN = {2: "function known(a) return a >= 0xC000 and a < 0xE000 end\n",
         3: "function known(a) return a >= 0x02000000 and a < 0x02040000 or a >= 0x03000000 and a < 0x03008000 end\n"}
RAM = {2: [(0xC000, 0x2000)], 3: [(0x02000000, 0x40000), (0x03000000, 0x8000)]}


def bridge(gen):
    with open(os.path.join(ROOT, f"mgba_gen{gen}_bridge.lua"), encoding="utf-8") as f:
        return f.read()


def fingerprint(data):
    value = 0xCBF29CE484222325
    for i in range(0, len(data), 8):
        word = int.from_bytes(data[i:i + 8], "little")
        value = (value ^ word) * 0x100000001B3 & 0xFFFFFFFFFFFFFFFF
    return f"{value:016x}"


def run(case, sources={}):
    gen = case["gen"]
    lua = lupa.LuaRuntime(encoding=None, unpack_returned_tuples=True)
    lua.execute((KNOWN[gen] + HARNESS).encode())
    if gen not in sources:
        sources[gen] = bridge(gen).encode()
    host = lua.globals()[b"H"]
    title = b""
    now, out = case["start"], []
    loaded = False
    for step in case["steps"]:
        kind, args = step[0], step[1:]
        if kind == "rom":
            host[b"rom"](args[0], bytes.fromhex(args[1]))
        elif kind == "romfile":
            with open(args[0], "rb") as f:
                host[b"rom"](0, f.read(ROM_SIZE))
        elif kind == "title":
            title = args[0].encode()
            host[b"rom"](0x134 if gen == 2 else 0xAC, title)
            host[b"title"](title)
        elif kind == "set":
            host[b"set"](args[0], bytes.fromhex(args[1]))
        elif kind == "file":
            with open(args[0], "rb") as f:
                raw = f.read()
            for at, size in RAM[gen]:
                host[b"set"](at, raw[:size])
                raw = raw[size:]
        elif kind == "counter":
            host[b"counter"](args[0])
        elif kind == "ask":
            host[b"ask"](args[0].encode())
        elif kind == "frames":
            if not loaded:
                host[b"clock"](now)
                lua.execute(sources[gen])
                loaded = True
            for _ in range(args[0]):
                now += args[1]
                for text in host[b"frame"](now):
                    if text is not None:
                        out.append(text.decode("utf-8"))
        elif kind == "memory":
            ram = b"".join(host[b"dump"](at, size) for at, size in RAM[gen])
            out.append(fingerprint(ram + host[b"romdump"](ROM_SIZE)))
        else:
            raise ValueError(kind)
    return dict(case, wanted=out)


ORDERS = ["GAEM", "GAME", "GEAM", "GEMA", "GMAE", "GMEA", "AGEM", "AGME", "AEGM", "AEMG", "AMGE", "AMEG",
          "EGAM", "EGMA", "EAGM", "EAMG", "EMGA", "EMAG", "MGAE", "MGEA", "MAGE", "MAEG", "MEGA", "MEAG"]
NAMES = [bytes([0xBB + (i * 7 + k) % 26 for k in range(4 + i % 6)]) for i in range(12)]
FR = [bytes([0, 234, 213, 0, 28, 232, 230, 217, 0, 217, 226, 234, 227, 237, 27, 0, 228, 213, 230, 254]),
      bytes([0, 217, 231, 232, 0, 217, 226, 234, 227, 237, 27, 0, 228, 213, 230, 254])]
EN = [(bytes([0, 221, 231, 254, 213, 214, 227, 233, 232, 0, 232, 227, 0, 233, 231, 217, 0]), b"\xad"),
      (bytes([0, 231, 217, 226, 232, 254, 227, 233, 232, 0]), b"\xab")]
PPS = "heal:" + ",".join(f"{k}={v}" for k, v in ((1, 35), (5, 20), (33, 35), (45, 40), (57, 15), (94, 10), (165, 1), (200, 63)))
MOVES = [0, 1, 5, 33, 45, 57, 94, 165, 200, 251]


def mon3(rng, name, alive=True):
    pid, trainer = rng.getrandbits(32) or 1, rng.getrandbits(32)
    if rng.random() < 0.2:
        low = rng.getrandbits(16)
        trainer = pid ^ (low << 16 | low) ^ rng.randrange(12)
    internal = rng.choice([rng.randrange(1, 252), rng.randrange(277, 412)])
    level = rng.choice([1, 100, rng.randrange(1, 101)])
    most = rng.choice([1, 2000, rng.randrange(5, 700)])
    hp = rng.randrange(1, most + 1) if alive else 0
    growth = struct.pack("<HHIBBH", internal, rng.randrange(400), rng.getrandbits(20), rng.getrandbits(8), 70, 0)
    attacks = struct.pack("<4H4B", *(rng.choice(MOVES) for _ in range(4)), *(rng.randrange(64) for _ in range(4)))
    blocks = {"G": growth, "A": attacks, "E": rng.randbytes(12), "M": rng.randbytes(12)}
    plain = b"".join(blocks[letter] for letter in ORDERS[pid % 24])
    total = sum(struct.unpack("<24H", plain)) & 0xFFFF
    key = pid ^ trainer
    secret = b"".join(struct.pack("<I", word ^ key) for word in struct.unpack("<12I", plain))
    status = rng.choice([0, 0, 0, 1, 7, 8, 0x10, 0x20, 0x40, 0x80, rng.getrandbits(32)])
    head = struct.pack("<II", pid, trainer) + name.ljust(10, b"\xff") + b"\x02\x02" + name.ljust(7, b"\xff")[:7] + b"\0"
    raw = head + struct.pack("<HH", total, 0) + secret + struct.pack("<IBBHHHHHHH", status, level, 0, hp, most, 5, 6, 7, 8, 9)
    assert len(raw) == 100
    return raw, pid, internal, most


def fighter(rng, mon, bad=False):
    _, pid, internal, most = mon
    stages = [rng.choice([6, 6, 0, 12, rng.randrange(13)]) for _ in range(7)]
    if bad:
        stages[rng.randrange(7)] = rng.choice([13, 255])
    raw = bytearray(0x58)
    struct.pack_into("<H", raw, 0, internal)
    raw[0x19:0x20] = bytes(stages)
    struct.pack_into("<H", raw, 0x2C, most)
    struct.pack_into("<I", raw, 0x48, pid)
    return bytes(raw)


G3 = {
    "BPE": dict(flags=0x02022FEC, text=0x02022E2C, party=0x238, enemy=0x02024744, live=0x020244EC, items=(0x560, 30),
                balls=(0x650, 16), battle=0x439, key=0xAC, count=-3, mons=0x02024084),
    "BPR": dict(flags=0x02022B4C, text=0x0202298C, party=0x38, enemy=0x0202402C, live=0x02024284, items=(0x310, 42),
                balls=(0x430, 13), battle=0x439, key=0xF20, count=-0x25B, mons=0x02023BE4),
    "AXV": dict(flags=0x020239F8, text=0x020238CC, party=0x238, enemy=0x030045C0, live=0x03004360, items=(0x560, 20),
                balls=(0x600, 16), battle=0x43D, key=None, count=-0x10, mons=0x02024A80),
}
G3["BPG"], G3["AXP"] = G3["BPR"], G3["AXV"]


def exp_code(rng, old):
    rom = bytearray(0x300)
    start = 0x40

    def put(at, *codes):
        struct.pack_into(f"<{len(codes)}H", rom, at, *codes)

    site, entry, ok = (start + 0x112, start - 0x2C, start + 0x13C) if old else (start + 0x106, start - 0x34, start + 0x12C)
    rom[start:start + 10] = b"\x19\x2C\x00\xD1\x01\x36\x01\x37\x05\x2F"
    put(site, 0x2C19, 0xD000 | rng.randrange(256))
    put(entry, 0x1C20, 0x210C, 0xF000 | rng.randrange(0x800), 0xF800 | rng.randrange(0x800))
    put(ok, 0x4800 | rng.randrange(0x800), 0, 0, 0, 0x4800 | rng.randrange(0x800), 0x4900 | rng.randrange(0x700))
    end = start + rng.choice([0x140, 0x200, 0x240, 0x242])
    rom[end:end + 4] = b"\x19\x2C\x05\xD1"
    if rng.random() < 0.2:
        rom[rng.choice([site, site + 3, entry, entry + 5, ok + 1])] ^= 0xFF
    return bytes(rom)


def noise(rng, spots):
    at, size = rng.choice(spots)
    return ["set", at + rng.randrange(size), rng.randbytes(rng.choice([1, 2, 4, 16])).hex()]


def case3(rng, number):
    code = rng.choice(list(G3))
    c = G3[code]
    steps = [["title", code + rng.choice("FFFEED")]]
    if rng.random() < 0.7:
        base = rng.randrange(0x100, 0x7F800, 4)
        steps.append(["rom", base, exp_code(rng, rng.random() < 0.5).hex()])
    count, foes = rng.randrange(0, 7), rng.randrange(0, 7)
    party = [mon3(rng, NAMES[i], rng.random() < 0.8) for i in range(count)]
    enemy = [mon3(rng, NAMES[6 + i if rng.random() < 0.9 else 6], rng.random() < 0.8) for i in range(foes)]
    first = 0x02025734 if code in ("AXV", "AXP") else rng.randrange(0x02026000, 0x02030000, 4)
    second = 0x02024EA4 if code in ("AXV", "AXP") else first - 0xFA4
    key = rng.choice([0, rng.getrandbits(32)]) if c["key"] else 0
    if code == "BPE":
        steps.append(["set", 0x03005D8C, struct.pack("<II", first, second).hex()])
    elif c["key"]:
        at = rng.choice([0x0300378C, 0x03004F58, 0x03005308])
        linked = rng.random() < 0.6
        steps.append(["set", at, struct.pack("<III", first, second if linked else second + 4, first + 0x3DE8).hex()])
        if not linked:
            second += 4
    if c["key"]:
        steps.append(["set", second + c["key"], struct.pack("<I", key).hex()])
    steps.append(["set", second + 0x28, rng.randbytes(49).hex()])
    place = struct.pack("<hhBB", rng.randrange(-20, 200), rng.randrange(-20, 200), rng.randrange(44), rng.randrange(90))
    steps.append(["set", first, place.hex()])
    low = key & 0xFFFF
    for name, held, most in (("items", [13, 68, 20, 4], 99), ("balls", [1, 4, 5, 12], 1200)):
        offset, slots = c[name]
        full = rng.random() < 0.15
        used = slots if full else rng.randrange(0, 6)
        rows = [(rng.choice(held[1:] if full else held), rng.randrange(1, most + 1)) for _ in range(used)]
        rows += [(0, 0)] * (slots - used)
        steps.append(["set", first + offset, b"".join(struct.pack("<HH", i, q ^ low) for i, q in rows).hex()])
    raw = b"".join(mon[0] for mon in party)
    mode = rng.choice(["live", "live", "both", "both", "saved", "moved"])
    if mode != "live":
        steps.append(["set", first + c["party"], raw.hex()])
    if mode in ("live", "both"):
        steps.append(["set", c["live"], raw.hex()])
        steps.append(["set", c["live"] + c["count"], f"{count:02x}"])
    if mode == "moved" and party:
        at = rng.randrange(0x02031000, 0x0203F000, 4)
        steps.append(["set", at, raw.hex()])
    steps.append(["set", c["enemy"], b"".join(mon[0] for mon in enemy).hex()])
    flags = rng.choice([0, 4, 5, 0xC, 0xC, 0xC, 0xD, 0x84, 0x10000004, 0x1000000C])
    steps.append(["set", c["flags"], struct.pack("<I", flags).hex()])
    main = rng.randrange(0x03000000, 0x03003000, 4)
    if rng.random() < 0.8:
        steps.append(["set", main, struct.pack("<IIII", rng.choice([0, 0x08001235]), 0x08002345, 0, 0).hex()])
        steps.append(["counter", main + 0x24])
        if rng.random() < 0.7:
            steps.append(["counter", main + 0x20])
        steps.append(["set", main + c["battle"], rng.choice(["00", "02", "02", "ff"])])
    if party and enemy and rng.random() < 0.6:
        pick = [rng.choice(party), rng.choice(enemy), rng.choice(party), rng.choice(enemy)]
        steps.append(["set", c["mons"], b"".join(fighter(rng, m, rng.random() < 0.15) for m in pick).hex()])
    if enemy and rng.random() < 0.7:
        name = rng.choice(enemy)[0][8:18].split(b"\xff")[0]
        before, after = rng.choice(EN)
        text = rng.choice([name + rng.choice(FR), b"\xbb\xbc" + before + name + after, name])
        steps.append(["set", c["text"], (text + b"\xff").hex()])
    steps = [step for step in steps if step[-1] != ""]
    spots = [(first, 0x700), (c["live"], 600), (c["enemy"], 600), (0x03000000, 0x8000), (0x03005D80, 32),
             (0x03004F50, 32), (second, 0x100), (c["mons"], 0x160), (c["text"], 40)]
    asks = ["expall:1", "expall:0", "expall:2", "repel", "repel:77", "repel:9999", "master_ball", "rare_candy", "money",
            PPS, "heal", "inconnue", "livelayout", " money ", "peek:2024000:10", "peek:203fff8:8", "peek:203fff8:9",
            "peek:2024000:1001", "peek:1000:4", f"peek:{c['live']:x}:20", f"swap:{first + 0x3000:x}:0000:abcd",
            f"swap:{first + 0x3000:x}:0100:abcd", f"swap:{first + 0x3000:x}:000:abc", f"swap:{first + 0x3000:x}:00:abcd"]
    asks.append(f"swap:3007fff:{'00'}:12")
    asks.append("swap:3007fff:0000:1234")
    steps += play(rng, number, spots, asks)
    return {"gen": 3, "start": 100.0, "steps": steps}


def play(rng, number, spots, asks):
    steps = []
    calm = number % 3 == 0
    for _ in range(rng.randrange(3, 9)):
        if not calm and rng.random() < 0.6:
            steps += [noise(rng, spots) for _ in range(rng.randrange(1, 5))]
        if rng.random() < 0.6:
            steps.append(["ask", rng.choice(asks)])
        steps.append(["frames", rng.choice([15, 15, 30, 7]), rng.choice([1 / 60, 1 / 60, 0.001, 0.25])])
    return steps + [["memory"]]


G2 = {
    "PM_CRYSTAL": dict(party=0xDCD7, foes=0xD280, slot=0xC663, foe=0xD206, mode=0xD22D, kind=0xD230, own=0xC62C,
                       stages=0xC6CC, map=0xDCB5, items=0xD892, balls=0xD8D7, tod=0xD269, caught=0xDE99),
    "POKEMON_GLD": dict(party=0xDA22, foes=0xDD55, slot=0xCB41, foe=0xD0EF, mode=0xD116, kind=0xD119, own=0xCB0C,
                        stages=0xCBAA, map=0xDA00, items=0xD5B7, balls=0xD5FC, tod=0xD157, caught=0xDBE4),
}
G2["POKEMON_SLV"] = G2["POKEMON_GLD"]


def mon2(rng):
    raw = bytearray(rng.randbytes(48))
    raw[0] = rng.randrange(1, 252)
    raw[2:6] = bytes(rng.choice(MOVES) for _ in range(4))
    raw[0x1F] = rng.choice([1, 100, rng.randrange(1, 101)])
    raw[0x20] = rng.choice([0, 0, 3, 8, 16, 32, 64, 128])
    if rng.random() < 0.3:
        raw[21:23] = bytes([rng.randrange(16) << 4 | 10, 0xAA])
    most = rng.choice([1, 999, rng.randrange(1, 1000)])
    raw[0x22:0x26] = struct.pack(">HH", rng.randrange(0, most + 1), most)
    return bytes(raw)


def fighting2(mon):
    out = bytearray(32)
    out[0:6] = mon[0:6]
    out[6:8] = mon[21:23]
    out[8:12] = mon[23:27]
    out[13], out[14] = mon[0x1F], mon[0x20]
    out[16:20] = mon[0x22:0x26]
    return bytes(out)


def party2(mons):
    return bytes([len(mons)]) + (bytes(m[0] for m in mons) + b"\xff").ljust(7, b"\0") + b"".join(mons)


def case2(rng, number):
    title = rng.choice(list(G2) + ["POKEMON_XXX"])
    c = G2.get(title, G2["POKEMON_GLD"])
    steps = [["title", title.ljust(15, "\0")]]
    if rng.random() < 0.7:
        share = bytes([0x7E, 0xE1, 0xFE, 0x39, 0x20, 0x03, 0x7A, 0xB1, 0x57, 0xCB, 0x21])
        split = bytes([0xAF, 0xCB, 0x38, 0x8A, 0x57, 0x0D, 0x20, 0xF8, 0xFE, 0x02, 0xD8])
        steps.append(["rom", 0x3C000 + rng.randrange(0x1000), share.hex()])
        steps.append(["rom", 0x3E000 + rng.randrange(0x1FF5), split.hex()])
    party, foes = [mon2(rng) for _ in range(rng.randrange(1, 7))], [mon2(rng) for _ in range(rng.randrange(1, 7))]
    steps.append(["set", c["party"], party2(party).hex()])
    steps.append(["set", c["foes"], party2(foes).hex()])
    slot = rng.randrange(len(foes))
    steps.append(["set", c["slot"], f"{slot:02x}"])
    steps.append(["set", c["foe"], fighting2(foes[slot]).hex()])
    steps.append(["set", c["mode"], rng.choice(["00", "00", "01", "02", "03"])])
    steps.append(["set", c["kind"], rng.choice(["00", "04", "06"])])
    steps.append(["set", c["own"], fighting2(rng.choice(party)).hex()])
    steps.append(["set", c["stages"], bytes(rng.randrange(1, 14) for _ in range(15)).hex()])
    x, y = rng.randrange(60), rng.randrange(60)
    steps.append(["set", c["map"], bytes([rng.randrange(27), rng.randrange(99), y, x]).hex()])
    for at in rng.sample([0xD4D6, 0xD1FD], rng.randrange(3)):
        steps.append(["set", at, bytes([rng.randrange(4)]).hex()])
        steps.append(["set", at + 8, bytes([rng.randrange(16)]).hex()])
        steps.append(["set", at + 0x10, bytes([x + 4, y + 4]).hex()])
    steps.append(["set", c["tod"], rng.choice(["00", "01", "02", "09"])])
    steps.append(["set", c["caught"], rng.randbytes(32).hex()])
    for name, cap in (("items", 20), ("balls", 12)):
        used = rng.choice([cap, rng.randrange(cap), rng.randrange(cap)])
        rows = b"".join(bytes([rng.choice([1, 2, 4, 5, 0x20, 0x33]), rng.randrange(0, 110)]) for _ in range(used))
        steps.append(["set", c[name], (bytes([used]) + rows + b"\xff").hex()])
    spots = [(c["party"], 296), (c["foes"], 296), (c["foe"], 32), (c["mode"], 4), (c["own"], 32), (c["stages"], 15),
             (c["map"], 4), (c["items"], 40), (c["balls"], 24)]
    asks = ["expall:1", "expall:0", "expall:2", "repel", "repel:77", "repel:9999", "master_ball", "rare_candy", "money",
            PPS, "heal", "inconnue", "livelayout", " money ", "peek:c000:10", "peek:dff8:8", "peek:dff8:9", "peek:bfff:4",
            f"peek:{c['party']:x}:30", "swap:c100:0000:abcd", "swap:c100:0100:abcd", "swap:c100:00:abcd", "swap:dfff:0000:1234"]
    steps += play(rng, number, spots, asks)
    if rng.random() < 0.5:
        walk = []
        for step in steps[-8:]:
            if step[0] == "frames" and rng.random() < 0.7:
                x += 1
                walk.append(["set", c["map"] + 3, bytes([x]).hex()])
                walk.append(["set", 0xD4E6, bytes([x + 4, y + 4]).hex()])
            walk.append(step)
        steps[-8:] = walk
    return {"gen": 2, "start": 100.0, "steps": steps}


def main():
    rng = random.Random(20261224)
    amount = int(sys.argv[1]) if len(sys.argv) > 1 else 240
    out = sys.argv[2] if len(sys.argv) > 2 else OUT
    if len(sys.argv) > 3:
        rng = random.Random(int(sys.argv[3]))
    with Pool() as pool:
        cases = pool.map(run, [(case3 if i % 2 else case2)(rng, i // 2) for i in range(amount)])
    os.makedirs(os.path.dirname(out), exist_ok=True)
    with open(out, "wb") as f:
        f.write(gzip.compress(json.dumps(cases, ensure_ascii=False, separators=(",", ":")).encode("utf-8"), 9, mtime=0))
    texts = [text for case in cases for text in case["wanted"]]
    print(len(cases), "cas,", len(texts), "sorties,", os.path.getsize(out), "octets")
    for part in ('"active":true', '"announced":true', '"trainer":true', '"safari":true', '"expAll":true', '"balls"', '"look"',
                 '"stages"', '"pos"', "ok:", "error:"):
        print(part, sum(part in text for text in texts), end="  ")
    print()


if __name__ == "__main__":
    main()
