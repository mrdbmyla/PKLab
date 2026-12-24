import base64
import gzip
import hashlib
import json
import os
import random
import struct
import sys
import tempfile
import time
from multiprocessing import Pool
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORK = ROOT / "_3dstest" / "rust_proto" / "coop" / "gb"
GOLDEN = WORK / "caisse" / "tests" / "golden" / "coop_gb.json"
SCENES = WORK / "scenes"
sys.path[:0] = [str(ROOT / "app"), str(WORK / "lua_env")]

import coop_collision
import coop_maps
import coop_mgba
import coop_overlay_any
import coop_sprites
import numpy
from PIL import Image

ROMS = [f"_3dstest/statuts/gb/{name}" for name in
        ("or.gbc", "ag.gbc", "cr.gbc", "ru.gba", "sa.gba", "em.gba", "rf.gba", "vf.gba")]
ROMS += ["_3dstest/exe2m/mgba_walk/" + name for name in ("rf1.gba", "rf2.gba", "rf3.gba", "cristal.gbc")]
ROMS += ["_g2test/roms/" + name for name in ("argent.gbc", "cristal_shiny.gbc", "or_orme.gbc", "ru_test.gba")]
PAGE = 64
SIZES = {2: 0x1E800, 3: 0x60800}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def canonical_links(links):
    if links is None:
        return None
    return [[*key, [[*other, *offset] for other, offset in sorted(out.items())]] for key, out in sorted(links.items())]


def rom_case(name):
    start = time.time()
    rom = (ROOT / name).read_bytes()
    gen = 3 if name.endswith(".gba") else 2
    case = {"rom": name, "sha": sha(rom), "gen": gen}
    with tempfile.TemporaryDirectory(prefix="coop_gb_") as folder:
        path = os.path.join(folder, "jeu")
        with open(path, "wb") as file:
            file.write(rom)
        if gen == 2:
            case["table"] = coop_sprites.gen2_sprite_table(path)
            links = coop_maps._gen2_links(rom)
        else:
            case["table"] = coop_sprites._table(rom)
            palettes = {}
            real = coop_sprites._palette
            coop_sprites._palette = lambda data, tag: palettes[tag] if tag in palettes else palettes.setdefault(tag, real(data, tag))
            try:
                player = coop_sprites.gen3_player_sheet(path)
                case["player"] = [*player.size, sha(player.tobytes())]
                coop_sprites._TABLES.clear()
                sheets = []
                for look in range(0, 259):
                    found, width = coop_sprites.gen3_look_sheet(path, look, folder)
                    if found is None:
                        sheets.append(None)
                        continue
                    with Image.open(found) as image:
                        sheets.append([width, *image.size, sha(image.convert("RGBA").tobytes())])
                case["sheets"] = sheets
            finally:
                coop_sprites._palette = real
            links = coop_maps._gen3_groups(rom)
    links = canonical_links(links)
    case["maps"], case["joined"] = len(links or ()), sum(len(entry[2]) for entry in links or ())
    case["links"] = sha(json.dumps(links, separators=(",", ":")).encode())
    print(name, "table", case["table"], "cartes", case["maps"], "liens", case["joined"],
          "feuilles", sum(1 for s in case.get("sheets", ()) if s), f"{time.time() - start:.1f} s", flush=True)
    return case


def blocked_cases():
    dice = random.Random("coop_gb")
    out = []
    edge = 2 ** 31 - 1
    for index in range(600):
        base = [edge, -edge - 1, 0, 40][index % 4]
        near = lambda: max(-edge - 1, min(edge, base + dice.randint(-2, 2)))
        local = None if index % 50 == 0 else [near(), near()]
        partners = [{"peer": str(k), "here": dice.random() < .85, "battle": dice.random() < .2,
                     "x": None if (away := dice.random() < .1) else near(), "y": None if away else near()} for k in range(dice.randint(0, 5))]
        bits = sum(1 << bit for bit in coop_collision.blocked(local, partners))
        gen, dx, dy = dice.choice((2, 3)), dice.randint(-9, 9), dice.randint(-9, 9)
        head = coop_overlay_any.project("mgba", gen, dx, dy)
        if head:
            width, height = coop_overlay_any.SCREENS[gen][:2]
            head = [round(head[0] * width), round(head[1] * height)]
        out.append({"local": local, "partners": partners, "bits": bits, "project": [gen, dx, dy, head]})
    return out


FAKE = r'''
local gen, code, title, rom = ...
MEM = ""
PARTNERS, LOCKED, TALK, KEYS, SENT, FRAME = nil, false, nil, 0, nil, 0
local byte = string.byte
local function at(offset, size)
    if offset < 0 or offset >= size then return nil end
    return offset
end
local ocp, vbk = 0, nil
local layers = {}
local function u8(o) return byte(MEM, o + 1) or 0 end
local bus
if gen == 2 then
    bus = function(a)
        if a >= 0xC000 and a < 0xE000 then return u8(a - 0xC000) end
        if a == 0xFF6A then return ocp | 0x40 end
        if a == 0xFF6B then return u8(0x2200 + (ocp & 63)) end
        if a == 0xFF4F then return vbk or u8(0x204F) end
        if a >= 0xFF00 and a < 0xFF80 then return u8(0x2000 + a - 0xFF00) end
        error("bus " .. a)
    end
else
    bus = function(a)
        if a >= 0x02000000 and a < 0x03000000 then return u8(a & 0x3FFFF) end
        if a >= 0x03000000 and a < 0x04000000 then return u8(0x40000 + (a & 0x7FFF)) end
        if a >= 0x08000000 and a < 0x0E000000 then return byte(rom, (a & 0x1FFFFFF) + 1) or 0 end
        return 0
    end
end
local function domain(read)
    return {read8 = function(_, o) return read(o) end,
            read16 = function(_, o) return read(o) | read(o + 1) << 8 end,
            readRange = function(_, o, n) local out = {} for i = 0, n - 1 do out[i + 1] = string.char(read(o + i)) end return table.concat(out) end,
            write8 = function() end}
end
emu = {memory = {}}
function emu:read8(a) return bus(a) end
function emu:read16(a) a = a & ~1 return bus(a) | bus(a + 1) << 8 end
function emu:read32(a) a = a & ~3 return bus(a) | bus(a + 1) << 8 | bus(a + 2) << 16 | bus(a + 3) << 24 end
function emu:write8(a, v)
    if a == 0xFF6A then ocp = v & 0xBF elseif a == 0xFF4F then vbk = 0xFE | v & 1 end
end
function emu:readRange(a, n) local out = {} for i = 0, n - 1 do out[i + 1] = string.char(bus(a + i)) end return table.concat(out) end
function emu:write16() end
function emu:write32() end
function emu:getGameTitle() return title end
function emu:getGameCode() return code end
function emu:currentFrame() return FRAME end
function emu:getKeys() return KEYS end
function emu:setKeys(k) SENT = k end
function emu:romSize() return #rom end
if gen == 2 then
    emu.memory.wram = domain(function(o) return u8(o) end)
    emu.memory.vram = domain(function(o) return u8(0x4000 + (bus(0xFF4F) & 1) * 0x2000 + o) end)
    emu.memory.oam = domain(function(o) return u8(0x2100 + o) end)
    emu.memory.cart0 = domain(function(o) return o >= 0 and byte(rom, o + 1) or 0xFF end)
else
    emu.memory.io = domain(function(o) return u8(0x48000 + o) end)
    emu.memory.oam = domain(function(o) return u8(0x48400 + o) end)
    emu.memory.vram = domain(function(o) return at(o, 0x18000) and u8(0x48800 + o) or 0 end)
    emu.memory.cart0 = domain(function(o) return byte(rom, o + 1) or 0 end)
end
local Image = {}
Image.__index = Image
function Image:getPixel(x, y)
    if x < 0 or y < 0 or x >= self.width or y >= self.height then return 0 end
    return self[y * self.width + x] or 0
end
function Image:setPixel(x, y, c)
    if x < 0 or y < 0 or x >= self.width or y >= self.height then return end
    self[y * self.width + x] = c
end
function Image:drawImage(source, x, y)
    for yy = 0, source.height - 1 do
        for xx = 0, source.width - 1 do self:setPixel(x + xx, y + yy, source:getPixel(xx, yy)) end
    end
end
image = {}
function image.new(w, h) return setmetatable({width = w, height = h}, Image) end
function image.load(path)
    local w, h, data = LOAD(path)
    if not w then return nil end
    local out = image.new(w, h)
    for i = 0, w * h - 1 do
        local r, g, b, a = byte(data, i * 4 + 1, i * 4 + 4)
        out[i] = a << 24 | r << 16 | g << 8 | b
    end
    return out
end
function emu:screenshotToImage()
    return {getPixel = function(_, x, y)
        if x < 0 or y < 0 or x >= 160 or y >= 144 then return 0xFF000000 end
        local o = 0x8000 + (y * 160 + x) * 4
        return 0xFF000000 | u8(o) << 16 | u8(o + 1) << 8 | u8(o + 2)
    end}
end
canvas = {}
function canvas:newLayer(w, h)
    local layer = {image = image.new(w, h), x = 0, y = 0}
    function layer:update() end
    function layer:setPosition(x, y) self.x, self.y = x, y end
    return layer
end
ORDER = {}
local plain = pairs
function pairs(t)
    local keys = {}
    for k in plain(t) do
        if type(k) ~= "string" then return plain(t) end
        keys[#keys + 1] = k
    end
    table.sort(keys, function(a, b)
        local x, y = ORDER[a] or 0, ORDER[b] or 0
        if x ~= y then return x < y end
        return a < b
    end)
    local i = 0
    return function() i = i + 1 if keys[i] ~= nil then return keys[i], t[keys[i]] end end
end
console = {log = function(_, text) LOG(text) end}
local kept = {frame = {}, keysRead = {}}
callbacks = {add = function(_, name, f) if kept[name] then table.insert(kept[name], f) end return 1 end}
socket = nil
local quiet = {read = function() return nil end, write = function(self) return self end, close = function() end, lines = function() return function() end end}
io.open = function(path, mode)
    if path:find("mgba_coop_partners.txt", 1, true) then
        if PARTNERS == nil then return nil end
        return {read = function() return PARTNERS end, close = function() end}
    elseif path:find("mgba_coop_lock.txt", 1, true) then
        if not LOCKED then return nil end
        return {read = function() return tostring(os.time()) end, close = function() end}
    elseif path:find("mgba_coop_talk.txt", 1, true) then
        return {write = function(_, text) TALK = text end, close = function() end}
    end
    if mode and mode:find("w") then return quiet end
    return nil
end
os.rename = function() return true end
os.remove = function() return true end
local coop
local function upvalue(f, wanted)
    for i = 1, 250 do
        local name, value = debug.getupvalue(f, i)
        if name == nil then return nil end
        if name == wanted then return value end
    end
end
local function pixels(img, w, h)
    local out = {}
    for i = 0, w * h - 1 do out[#out + 1] = string.pack("<I4", (img[i] or 0) & 0xFFFFFFFF) end
    return table.concat(out)
end
function STEP(frame)
    FRAME, ocp, vbk = frame, 0, nil
    for _, f in ipairs(kept.frame) do f() end
    if not coop then coop = upvalue(upvalue(kept.frame[#kept.frame], "coopStep"), "coop") end
    if coop.error then error(COOP_ERR) end
    if COOP_LOOK then return COOP_LOOK[1], COOP_LOOK[2], COOP_LOOK[3] end
end
function DRAWN(peer)
    local p = coop.partners[peer]
    if not p or not p.shown then return nil end
    return p.sx, p.sy, pixels(p.layerImage, 32, 32), p.nameVisible and p.nx, p.nameVisible and p.ny, p.nameW, p.nameH,
           p.nameVisible and pixels(p.nameSource, p.nameW, p.nameH)
end
function PRESS()
    SENT, TALK = nil, nil
    for _, f in ipairs(kept.keysRead) do f() end
    return SENT or KEYS, TALK
end
'''


def label_size(partner):
    if partner.get("invited") is not None and not partner.get("battle"):
        return 25, 21
    return len(partner.get("nickname") or "?") * 6 + 3, 11


def fake_label(folder, kind, size, tint):
    path = os.path.join(folder, f"{kind}_{size[0]}_{tint}.png")
    if not os.path.isfile(path):
        image = Image.new("RGBA", size, (tint, 255 - tint, size[0] % 256, 255))
        image.putpixel((0, 0), (0, 0, 0, 0))
        image.save(path)
    return path


def tint_of(partner):
    return 200 + partner["invited"] if partner.get("invited") is not None and not partner.get("battle") else len(partner.get("color") or "") * 9


def lua_replay(gen, rom, scene, memory):
    from lupa.lua54 import LuaRuntime
    lua = LuaRuntime(encoding=None, unpack_returned_tuples=True)
    log = []
    images = {}

    def load(path):
        path = path.decode()
        if path not in images:
            with Image.open(path) as image:
                image = image.convert("RGBA")
                images[path] = image.width, image.height, image.tobytes()
        return images[path]

    values = lua.globals()
    values[b"LOAD"], values[b"LOG"] = load, lambda text: log.append(text)
    code = b"AGB-" + rom[0xAC:0xB0]
    title = rom[0x134:0x144]
    lua.eval(b"function(text, ...) assert(load(text))(...) end")(FAKE.encode(), gen, code, title, rom)
    bridge = (ROOT / f"mgba_gen{gen}_bridge.lua").read_bytes()
    flat = bytearray(SIZES[gen])
    cursor = 0
    out = []
    with tempfile.TemporaryDirectory(prefix="coop_gb_") as folder:
        path = os.path.join(folder, "jeu.gba" if gen == 3 else "jeu.gbc")
        with open(path, "wb") as file:
            file.write(rom)
        coop_mgba.name_image = lambda name, color, _folder: fake_label(folder, "nom", (len(name) * 6 + 3, 11), len(color or "") * 9)
        coop_mgba.trade_image = lambda frame, _folder: fake_label(folder, "troc", (25, 21), 200 + frame)
        writer = coop_mgba.MgbaPartners(folder, gen, path)
        for number, step in enumerate(scene, 1):
            count = struct.unpack_from("<I", memory, cursor)[0]
            cursor += 4
            for _ in range(count):
                offset = struct.unpack_from("<I", memory, cursor)[0]
                flat[offset:offset + PAGE] = memory[cursor + 4:cursor + 4 + PAGE]
                cursor += 4 + PAGE
            values[b"MEM"] = bytes(flat)
            if number == 1:
                lua.execute(bridge)
            writer.write([dict(p, x=p["at"][0] if p["at"] else None, y=p["at"][1] if p["at"] else None) for p in step["partners"]],
                         step["map"], step["visible"])
            coop_mgba.coop_collision.set_enabled(folder, step["collide"]) if step.get("toggle") else None
            values[b"PARTNERS"] = Path(writer.path).read_bytes()
            values[b"LOCKED"] = step["locked"]
            values[b"ORDER"] = lua.table_from({peer.encode(): rank for rank, peer in enumerate(step["order"], 1)})
            look = values[b"STEP"](number)
            width, height = (160, 144) if gen == 2 else (240, 160)
            if gen == 2:
                screen = numpy.frombuffer(bytes(flat[0x8000:0x8000 + 160 * 144 * 4]), "u1").reshape(144, 160, 4).copy()
            else:
                screen = numpy.zeros((160, 240, 4), "u1")
            drawn, labels = [], []
            for peer in step["order"]:
                got = values[b"DRAWN"](peer.encode())
                if got is None:
                    continue
                x, y, sprite, nx, ny, nw, nh, plate = got
                paste(screen, x, y, 32, 32, sprite)
                labels.append((nx, ny, nw, nh, plate))
                drawn.append([peer, x, y, nx, ny])
            for nx, ny, nw, nh, plate in labels:
                paste(screen, nx, ny, nw, nh, plate)
            values[b"KEYS"] = step["keys"]
            sent, talk = values[b"PRESS"]()
            out.append({"look": list(look) if look else None, "drawn": drawn, "screen": sha(screen.tobytes())[:16],
                        "blocked": step["keys"] & ~sent, "talk": talk.decode() if talk else None})
    errors = [text for text in log if b"rror" in text or b"Coop" in text]
    assert not errors, errors[:3]
    return out


def paste(screen, x, y, width, height, data):
    picture = numpy.frombuffer(data, "<u4").reshape(height, width)
    rows, columns = numpy.nonzero(picture >> 24)
    keep = (rows + y >= 0) & (rows + y < screen.shape[0]) & (columns + x >= 0) & (columns + x < screen.shape[1])
    rows, columns = rows[keep], columns[keep]
    colors = picture[rows, columns]
    screen[rows + y, columns + x] = numpy.stack([colors >> 16 & 255, colors >> 8 & 255, colors & 255, numpy.full(len(colors), 255)], 1)


def orders(scene):
    known = []
    for number, step in enumerate(scene, 1):
        if number % 4 == 1 and step["visible"] and step["map"] is not None:
            known += [p["peer"] for p in step["partners"] if p["here"] and p["at"] and p["peer"] not in known]
        step["order"] = list(known)
    return scene


def replay_real(name):
    folder = SCENES / name
    head = json.loads((folder / "tete.json").read_text("utf-8"))
    scene = orders([json.loads(line) for line in (folder / "scene.jsonl").read_text("utf-8").splitlines()])
    out = lua_replay(head["gen"], Path(head["rom"]).read_bytes(), scene, (folder / "mem.bin").read_bytes())
    (folder / "lua.jsonl").write_text("\n".join(json.dumps(step) for step in out), "utf-8", newline="\n")
    print(name, len(out), "images,", sum(1 for s in out if s["drawn"]), "avec dessin,",
          sum(1 for s in out if s["blocked"]), "touches,", sum(1 for s in out if s["talk"]), "discussions", flush=True)


def fake_rom(gen, code, dice):
    rom = bytearray(0x10000)
    if gen == 2:
        rom[0x134:0x134 + len(code)] = code
        rom[0x8000:0x10000] = dice.randbytes(0x800) * 16
        for index in range(100):
            start = 0x4000 + dice.randrange(0, 0x3000)
            length = dice.choice((0x40, 0x80, 0xC0))
            entry = struct.pack("<HBBBB", start, length, dice.choice((2, 3)), dice.randint(1, 4), dice.randint(0, 8))
            rom[0x4100 + 6 * index:0x4106 + 6 * index] = entry
        return bytes(rom)
    rom[0xAC:0xB0] = code
    pointer = lambda offset: struct.pack("<I", 0x08000000 + offset)
    rom[0x8000:0xC000] = dice.randbytes(0x400) * 16
    for index in range(8):
        rom[0x400 + 8 * index:0x408 + 8 * index] = pointer(0x600 + 32 * index) + struct.pack("<HH", 0x1100 + index, 0)
        rom[0x600 + 32 * index:0x620 + 32 * index] = struct.pack("<16H", *(dice.randrange(0x8000) for _ in range(16)))
    rom[0x440:0x448] = pointer(0x600) + struct.pack("<HH", 0x11FF, 0)
    for index in range(70):
        width, height = (16, 32) if index == 0 else dice.choice(((16, 32), (32, 32), (16, 16), (64, 64)))
        frames = dice.choice((9, 18, 12, 4)) if index else 9
        images = 0x2000 + 0x90 * index
        for frame in range(frames):
            rom[images + 8 * frame:images + 8 * frame + 8] = pointer(0x8000 + 32 * dice.randrange(0x180)) + struct.pack("<I", width * height // 2)
        graphics = 0x1000 + 36 * index
        rom[graphics:graphics + 36] = struct.pack("<HHHHhh", 0xFFFF, 0x1100 + (index % 9 if index else 0), 0, width * height // 2, width, height) + bytes(16) + pointer(images) + bytes(4)
        rom[0x800 + 4 * index:0x804 + 4 * index] = pointer(graphics)
    return bytes(rom)


def fake_mon(dice):
    words = [dice.getrandbits(32) for _ in range(12)]
    words[0] = 25 | words[0] & 0xFFFF0000
    total = sum((word & 0xFFFF) + (word >> 16) for word in words) & 0xFFFF
    pid, owner = 24 * 1000, dice.getrandbits(32)
    raw = struct.pack("<II", pid, owner) + bytes(20) + struct.pack("<HH", total, 0) + b"".join(struct.pack("<I", w ^ pid ^ owner) for w in words)
    return raw + struct.pack("<IBBHHH", 0, 12, 0, 30, 31, 0) + bytes(8)


def synth(gen, code, seed, frames):
    dice = random.Random(seed)
    rom = fake_rom(gen, code, dice)
    flat = bytearray(SIZES[gen])
    put = lambda offset, data: flat.__setitem__(slice(offset, offset + len(data)), data)
    x, y, area = 20, 20, (3, 4)
    face, partners, scene, memory, sent = 1, {}, [], bytearray(), bytes(SIZES[gen])
    ahead, step_at, battle, locked = [0, 0], -99, False, False
    crystal = code == b"PM_CRYSTAL"
    kanto = code[:3] in (b"BPR", b"BPG")
    base = {2: 0, 3: 0x25734 if code[:2] == b"AX" else 0x25000}[gen]
    if gen == 2:
        flat[0x4000:0x8000] = dice.randbytes(0x200) * 32
        flat[0x8000:] = b"".join(bytes(dice.choice(((8, 24, 80, 255), (200, 120, 40, 255), (248, 248, 248, 255), (96, 160, 96, 255)))) * 8 for _ in range(160 * 18))
        put(0x2200, struct.pack("<32H", *(dice.randrange(0x8000) for _ in range(32))))
    else:
        flat[0x48800:0x60800] = bytes(v if dice.random() < .5 else 0 for v in dice.randbytes(0x300)) * 128
        put(base + 0x38, fake_mon(dice))
    keys = 0
    for number in range(1, frames + 1):
        if dice.random() < .004:
            x, y, area = dice.randint(8, 60), dice.randint(8, 60), (area[0], dice.randint(1, 9))
            step_at = -99
        length = 8 if number % 600 > 300 else 16
        if number - step_at >= length and dice.random() < .5:
            face = dice.randint(1, 4)
            if dice.random() < .7:
                across, down = ((0, 1), (0, -1), (-1, 0), (1, 0))[face - 1]
                x, y, step_at = x + across, y + down, number
                ahead = [ahead[0] - 16 * across, ahead[1] - 16 * down]
        battle = battle if dice.random() < .99 else dice.random() < .12
        busy = dice.random() < .2
        if gen == 2:
            for axis, register in ((0, 0x2043), (1, 0x2042)):
                move = max(-2, min(2, -ahead[axis])) if dice.random() < .97 else 0
                ahead[axis] += move
                flat[register] = (flat[register] + move) % 256
            where, party, mode, script = (0x1CB5, 0x1CD7, 0x122D, 0x1437) if crystal else (0x1A00, 0x1A22, 0x1116, 0x115E)
            put(where, bytes((area[0], area[1], y, x)))
            flat[party], flat[mode], flat[script] = 3, dice.choice((1, 2)) if battle else 0, busy
            for spot in (0x14D6, 0x11FD):
                here = (spot == 0x14D6) == crystal
                flat[spot], flat[spot + 8] = 1 + number // 200 if here else 0, (face - 1) * 4
                flat[spot + 0x10], flat[spot + 0x11] = x + 4, y + 4
            flat[0x2040] = dice.choice((0xE3, 0xE7, 0xC3, 0xC7)) if number % 20 == 1 else flat[0x2040]
            flat[0x204A], flat[0x204B], flat[0x204F] = dice.randrange(150), 7 + dice.choice((0, 0, 80)), 0xFE
            for index in range(40):
                put(0x2100 + 4 * index, bytes((dice.randrange(160), dice.randrange(168), dice.randrange(128), dice.randrange(256) if index % 3 else 8)))
            for index in range(4):
                put(0x2100 + 4 * index, bytes((76 + index // 2 * 8, 72 + index % 2 * 8, index, dice.choice((0, 0x20)))))
        else:
            put(base, struct.pack("<hhBB", x, y, *area))
            if kanto and number % 700 < 350:
                put(0x40000 + 0x5308, struct.pack("<III", 0x02000000 + base, 0x02000000 + base - 0xFA4, 0x02000000 + base + 0x3DE8))
            elif kanto:
                put(0x40000 + 0x5308, struct.pack("<III", 0x02000000 + base, 0, 0))
            else:
                put(0x40000 + 0x5D8C, struct.pack("<I", 0x02000000 + base))
            main = 0x40000 + 0x1000
            put(main, struct.pack("<IIII", 0x08000101, 0x08000201, 0, 0))
            put(main + 0x20, struct.pack("<II", number, number))
            flat[main + (0x43D if code[:2] == b"AX" else 0x439)] = 2 if battle else 0
            for lock in (0xF2C, 0xF9C, 0x6A4):
                flat[0x40000 + lock] = busy
            put(0x40000 + 0x2000 if number % 900 < 450 else 0x30000, struct.pack("<BBBBBB10xHH4xB", 1, 0, 1, 0, 0, number // 200, x + 7, y + 7, face))
            if number % 6 == 1:
                put(0x48000, struct.pack("<H", 0x1000 | dice.randrange(16) << 8 | dice.choice((0, 0x40))))
                for layer in range(4):
                    put(0x48008 + 2 * layer, struct.pack("<H", dice.randrange(4) | dice.randrange(4) << 2 | dice.choice((0, 0x80)) | dice.randrange(32) << 8 | dice.randrange(4) << 14))
                put(0x48010, struct.pack("<8H", *(dice.randrange(512) for _ in range(8))))
                for index in range(128):
                    put(0x48400 + 8 * index, struct.pack("<HHH", dice.getrandbits(16) & ~(0xF00 if index % 2 else 0), dice.getrandbits(16), dice.getrandbits(16)))
                put(0x48400, struct.pack("<HHH", 0x8000 | 56, 0x8000 | 112, 0x800 | 1))
        for peer in ("a", "b", "c", "d"):
            p = partners.setdefault(peer, {"peer": peer, "nickname": dice.choice(("Ana", "", "Bartholomew", "z")), "here": True, "at": [x + 1, y], "battle": False,
                                           "color": None, "look": 0, "face": 1, "gait": 0, "invited": None})
            if number % 16 == ord(peer) % 16 or peer == "b" and number % 8 == 0:
                side = dice.choice(((0, 1), (0, -1), (-1, 0), (1, 0), (0, 0)))
                p["at"] = [p["at"][0] + side[0], p["at"][1] + side[1]] if p["at"] else [x, y]
                if abs(p["at"][0] - x) + abs(p["at"][1] - y) > 6:
                    p["at"] = [x + dice.randint(-2, 2), y + dice.randint(-2, 2)]
                p["face"], p["gait"] = dice.randint(0, 5), dice.randint(0, 1)
            if dice.random() < .006:
                p.update(look=dice.choice((0, 1, 2, 5, 9, dice.randint(1, 90), 255)), battle=dice.random() < .2, here=dice.random() < .8,
                         color=dice.choice((None, "#ff8800")), invited=dice.choice((None, None, 0, 3)))
            if dice.random() < .002:
                p["at"] = dice.choice((None, [2 ** 31 - 1, -2 ** 31], [x, y + 200]))
        if dice.random() < .03:
            across, down = ((0, 1), (0, -1), (-1, 0), (1, 0))[face - 1]
            partners["a"].update(at=[x + across, y + down], here=True, battle=False)
        if number % 15 == 1:
            locked = dice.random() < .1
        keys = dice.choice((0, 0, 1, 1, 1, 16, 32, 64, 128, 17, 129, 0x3FF)) if dice.random() < .3 else keys
        scene.append({"partners": [dict(p) for p in partners.values()], "map": None if dice.random() < .02 else list(area),
                      "visible": dice.random() > .02, "keys": keys, "collide": True, "locked": locked})
        pages = [offset for offset in range(0, len(flat), PAGE) if flat[offset:offset + PAGE] != sent[offset:offset + PAGE]]
        memory += struct.pack("<I", len(pages)) + b"".join(struct.pack("<I", offset) + flat[offset:offset + PAGE] for offset in pages)
        sent = bytes(flat)
    return rom, orders(scene), bytes(memory)


def pack(data):
    return base64.b64encode(gzip.compress(data, 9, mtime=0)).decode()


def synth_case(job):
    gen, code, seed, frames = job
    rom, scene, memory = synth(gen, code, seed, frames)
    out = lua_replay(gen, rom, scene, memory)
    print(code, len(out), "images,", sum(1 for s in out if s["drawn"]), "avec dessin,", sum(1 for s in out if s["blocked"]), "touches,",
          sum(1 for s in out if s["talk"]), "discussions", flush=True)
    slim = [{key: value for key, value in step.items() if key not in ("order",)} for step in scene]
    return {"name": code.decode(), "gen": gen, "frames": len(scene), "rom": pack(rom), "memory": pack(memory),
            "scene": pack("\n".join(json.dumps(step, separators=(",", ":")) for step in slim).encode()),
            "expected": pack("\n".join(json.dumps(step, separators=(",", ":")) for step in out).encode())}


SYNTH = [(2, b"PM_CRYSTAL", 1, 900), (2, b"POKEMON_GLD", 2, 600), (3, b"BPEF", 3, 700), (3, b"BPRF", 4, 1000), (3, b"AXVF", 5, 500)]


def main(argv):
    if argv[:1] == ["scenes"]:
        with Pool(2) as pool:
            pool.map(replay_real, argv[1:] or sorted(path.name for path in SCENES.iterdir() if path.is_dir()), 1)
        return
    golden = json.loads(GOLDEN.read_text("utf-8")) if GOLDEN.exists() else {}
    with Pool(2) as pool:
        names = argv[1:] if argv[:1] == ["rom"] else ROMS if "roms" in argv else []
        if names:
            found = pool.map(rom_case, names, 1)
            golden["roms"] = [case for case in golden.get("roms", ()) if case["rom"] not in names] + found
            golden["blocked"] = blocked_cases()
        if "synth" in argv:
            golden["scenes"] = pool.map(synth_case, SYNTH, 1)
    GOLDEN.write_text(json.dumps(golden, separators=(",", ":")), "utf-8", newline="\n")
    print(GOLDEN, GOLDEN.stat().st_size)


if __name__ == "__main__":
    main(sys.argv[1:])
