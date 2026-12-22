
local GAMES = {
    PM_CRYSTAL = {
        key = "CRYSTAL",
        partyCount = 0xDCD7, otPartyCount = 0xD280, curOTMon = 0xC663, enemyMon = 0xD206,
        battleMode = 0xD22D, battleType = 0xD230, battleMon = 0xC62C, statLevels = 0xC6CC, mapGroup = 0xDCB5, repel = 0xDCA1, money = 0xD84E, numItems = 0xD892, numBalls = 0xD8D7, timeOfDay = 0xD269, caught = 0xDE99,
    },
    POKEMON_GLD = {
        key = "GOLD",
        partyCount = 0xDA22, otPartyCount = 0xDD55, curOTMon = 0xCB41, enemyMon = 0xD0EF,
        battleMode = 0xD116, battleType = 0xD119, battleMon = 0xCB0C, statLevels = 0xCBAA, mapGroup = 0xDA00, repel = 0xD9EB, money = 0xD573, numItems = 0xD5B7, numBalls = 0xD5FC, timeOfDay = 0xD157, caught = 0xDBE4,
    },
}
GAMES.POKEMON_SLV = {}
for k, v in pairs(GAMES.POKEMON_GLD) do GAMES.POKEMON_SLV[k] = v end
GAMES.POKEMON_SLV.key = "SILVER"

local POCKETS = {items = {field = "numItems", cap = 20}, balls = {field = "numBalls", cap = 12}}
local CHEATS = {
    master_ball = {pocket = "balls", item = 1},
    rare_candy = {pocket = "items", item = 0x20},
    money = {money = true},
}
local MAX_MONEY = 999999
local OUT_PATH = "C:/pkmn/gen3_raw.json"
local CHEAT_REQUEST_PATH = "C:/pkmn/gen3_cheat_request.txt"
local CHEAT_RESULT_PATH = "C:/pkmn/gen3_cheat_result.txt"
local MON_SIZE = 48

local wram = nil
local cfg = nil

local function r8(addr) return wram:read8(addr - 0xC000) end
local function w8(addr, v) wram:write8(addr - 0xC000, v & 0xFF) end
local function r16(addr) return (r8(addr) << 8) | r8(addr + 1) end

local function currentConfig()
    local title = (emu:getGameTitle() or ""):gsub("%z", ""):gsub("%s+$", "")
    for prefix, c in pairs(GAMES) do
        if title:sub(1, #prefix) == prefix then return c end
    end
    return nil
end

local function speciesListOk(countAddr)
    local n = r8(countAddr)
    if n < 1 or n > 6 then return false end
    for i = 1, n do
        local s = r8(countAddr + i)
        if s < 1 or s > 251 then return false end
    end
    if r8(countAddr + n + 1) ~= 0xFF then return false end
    local first = countAddr + 8
    for i = 0, n - 1 do
        local m = first + i * MON_SIZE
        if r8(m) ~= r8(countAddr + 1 + i) then return false end
        local lv = r8(m + 0x1F)
        if lv < 1 or lv > 100 then return false end
    end
    return true
end

local function readMon(addr, battle)
    local species, level, hp, hpMax, dvA, dvB, otid, item, status
    species = r8(addr)
    if species < 1 or species > 251 then return nil end
    item = r8(addr + 1)
    local ppAt = battle and 8 or 23
    local mv, pp = {}, {}
    for k = 0, 3 do
        mv[k + 1] = r8(addr + 2 + k)
        pp[k + 1] = r8(addr + ppAt + k) & 0x3F
    end
    if battle then
        dvA, dvB = r8(addr + 6), r8(addr + 7)
        level, hp, hpMax = r8(addr + 13), r16(addr + 16), r16(addr + 18)
        status = r8(addr + 14)
        otid = -1
    else
        otid = r16(addr + 6)
        dvA, dvB = r8(addr + 21), r8(addr + 22)
        level, hp, hpMax = r8(addr + 0x1F), r16(addr + 0x22), r16(addr + 0x24)
        status = r8(addr + 0x20)
    end
    if level < 1 or level > 100 or hpMax < 1 or hpMax > 999 or hp > hpMax then return nil end
    return string.format('{"species":%d,"level":%d,"hpCur":%d,"hpMax":%d,"otid":%d,"item":%d,"status":%d,"dv":{"atk":%d,"def":%d,"spe":%d,"spc":%d},"moves":[%d,%d,%d,%d],"pp":[%d,%d,%d,%d]}',
        species, level, hp, hpMax, otid, item, status, dvA >> 4, dvA & 15, dvB >> 4, dvB & 15,
        mv[1], mv[2], mv[3], mv[4], pp[1], pp[2], pp[3], pp[4])
end

local function stagesJson(addr)
    local v = {}
    for k = 0, 6 do
        local x = r8(addr + k)
        if x < 1 or x > 13 then return "" end
        v[#v + 1] = tostring(x - 7)
    end
    return ',"stages":[' .. table.concat(v, ",") .. "]"
end

local function inBattle()
    local mode = r8(cfg.battleMode)
    return mode == 1 or mode == 2
end

local function readParty(countAddr)
    local out = {}
    if not speciesListOk(countAddr) then return out end
    local bm = inBattle() and cfg.battleMon or nil
    for i = 0, r8(countAddr) - 1 do
        local a = countAddr + 8 + i * MON_SIZE
        local m = readMon(a, false)
        if not m then return {} end
        if bm and r8(a) == r8(bm) and r8(a + 0x1F) == r8(bm + 13) and r8(a + 21) == r8(bm + 6) and r8(a + 22) == r8(bm + 7) then
            m = m:sub(1, -2) .. stagesJson(cfg.statLevels) .. "}"
            bm = nil
        end
        table.insert(out, m)
    end
    return out
end

local function readEnemy()
    local mode = r8(cfg.battleMode)
    if mode ~= 1 and mode ~= 2 then return {}, nil end
    local active = readMon(cfg.enemyMon, true)
    if active then active = active:sub(1, -2) .. stagesJson(cfg.statLevels + 8) .. ',"active":true}' end
    if mode == 1 then
        return active and {active} or {}, "wild"
    end
    local party = {}
    local n = r8(cfg.otPartyCount)
    if n < 1 or n > 6 then return active and {active} or {}, "trainer" end
    local cur = wram:read8(cfg.curOTMon - 0xC000)
    for i = 0, n - 1 do
        local m
        if i == cur and active then m = active else m = readMon(cfg.otPartyCount + 8 + i * MON_SIZE, false) end
        if m then table.insert(party, m) end
    end
    return party, "trainer"
end

local function giveItem(pocketName, itemId)
    local p = POCKETS[pocketName]
    local countAddr = cfg[p.field]
    local n = r8(countAddr)
    if n > p.cap then return false, "sac non localisé (vérifie que la partie est bien chargée)" end
    for i = 0, n - 1 do
        if r8(countAddr + 1 + i * 2) == itemId then
            w8(countAddr + 2 + i * 2, 99)
            return true
        end
    end
    if n >= p.cap then return false, "sac plein" end
    w8(countAddr + 1 + n * 2, itemId)
    w8(countAddr + 2 + n * 2, 99)
    w8(countAddr + 3 + n * 2, 0xFF)
    w8(countAddr, n + 1)
    return true
end

local function parsePP(arg)
    local t = {}
    for mv, pp in (arg or ""):gmatch("(%d+)=(%d+)") do t[tonumber(mv)] = tonumber(pp) end
    return t
end

local function healParty(arg)
    if inBattle() then return false, "pas pendant un combat" end
    local base = parsePP(arg)
    local n = r8(cfg.partyCount)
    for i = 0, n - 1 do
        local a = cfg.partyCount + 8 + i * MON_SIZE
        for k = 0, 3 do
            local mv = r8(a + 2 + k)
            local b = base[mv]
            if mv ~= 0 and b then
                local ups = r8(a + 23 + k) >> 6
                local mx = math.min(b + ups * math.min(b // 5, 7), 63)
                w8(a + 23 + k, (ups << 6) | mx)
            end
        end
        w8(a + 0x20, 0)
        w8(a + 0x22, r8(a + 0x24))
        w8(a + 0x23, r8(a + 0x25))
    end
    return true, tostring(n)
end

local expSites = nil

local function expFind()
    if expSites then return expSites end
    local rom = emu.memory.cart0
    local data = rom:readRange(0x3C000, 0x4000)
    local a = data:find("\x7E\xE1\xFE\x39..\x7A\xB1\x57\xCB\x21")
    local b = data:find("\xAF\xCB\x38\x8A\x57\x0D\x20\xF8\xFE\x02.")
    if not a or not b then return nil end
    expSites = {{0x3C000 + a + 3, 0x20, 0x00}, {0x3C000 + a + 4, 0x03, 0x00}, {0x3C000 + b + 9, 0xD8, 0xC9}}
    return expSites
end

local function expAllOn()
    local s = expFind()
    return s ~= nil and emu.memory.cart0:read8(s[1][1]) == s[1][3]
end

local function setExpAll(on)
    local s = expFind()
    if not s then return false, "calcul d'expérience introuvable" end
    for _, p in ipairs(s) do emu.memory.cart0:write8(p[1], on and p[3] or p[2]) end
    if expAllOn() ~= on then return false, "écriture impossible" end
    return true, on and "1" or "0"
end

local function liveSame(addr, hex)
    for i = 0, #hex / 2 - 1 do
        if r8(addr + i) ~= tonumber(hex:sub(2 * i + 1, 2 * i + 2), 16) then return false end
    end
    return true
end

local function liveRequest(cheatKey)
    if cheatKey == "livelayout" then
        if inBattle() then return false, "combat" end
        return true, cfg.key
    end
    local a, n = cheatKey:match("^peek:(%x+):(%x+)$")
    if a then
        a, n = tonumber(a, 16), tonumber(n, 16)
        if a < 0xC000 or a + n > 0xE000 then return false, "hors mémoire" end
        local out = {}
        for i = 0, n - 1 do out[#out + 1] = string.format("%02x", r8(a + i)) end
        return true, table.concat(out)
    end
    local b, old, new = cheatKey:match("^swap:(%x+):(%x+):(%x+)$")
    if b then
        b = tonumber(b, 16)
        if inBattle() then return false, "combat" end
        if #old ~= #new or b < 0xC000 or b + #new / 2 > 0xE000 or not liveSame(b, old) then return false, "changé" end
        for i = 0, #new / 2 - 1 do w8(b + i, tonumber(new:sub(2 * i + 1, 2 * i + 2), 16)) end
        return liveSame(b, new), ""
    end
    return nil
end

local rng = {add = nil, sub = nil}

local function rngSeed(seed)
    if not rng.add then
        local rom = emu:readRange(0, 0x4000)
        rng.add = rom:match("\xF0\x04\x47\xF0(.)\x88\xE0%1")
        rng.sub = rom:match("\xF0\x04\x47\xF0(.)\x98\xE0%1")
    end
    if not rng.add or not rng.sub then return false, "hasard inconnu" end
    local add, take = 0xFF00 + rng.add:byte(), 0xFF00 + rng.sub:byte()
    emu:write8(add, seed & 0xFF)
    emu:write8(take, (seed >> 8) & 0xFF)
    return emu:read8(add) == seed & 0xFF and emu:read8(take) == (seed >> 8) & 0xFF, string.format("%x,%x", add, take)
end

local function runCheat(cheatKey)
    local mode, seed = cheatKey:match("^(%a+)seed:(%x+)$")
    if mode == "load" or mode == "re" then
        if mode == "load" and not emu:loadStateSlot(1) then return false, "état absent" end
        return rngSeed(tonumber(seed, 16))
    end
    if cheatKey == "savestate1" then return emu:saveStateSlot(1), "" end
    if cheatKey == "loadstate1" then return emu:loadStateSlot(1), "" end
    if not cfg then return false, "jeu non pris en charge" end
    wram = emu.memory and emu.memory.wram
    local liveOk, liveDetail = liveRequest(cheatKey)
    if liveOk ~= nil then return liveOk, liveDetail end
    local expArg = cheatKey:match("^expall:([01])$")
    if expArg then return setExpAll(expArg == "1") end
    local healArg = cheatKey:match("^heal:?(.*)$")
    if healArg then
        if not speciesListOk(cfg.partyCount) then return false, "partie non chargée" end
        return healParty(healArg)
    end
    local repelArg = cheatKey:match("^repel:?(%d*)$")
    if repelArg then
        if not speciesListOk(cfg.partyCount) then return false, "partie non chargée" end
        local steps = math.min(255, tonumber(repelArg) or 250)
        emu:write8(cfg.repel, steps)
        return true, tostring(steps)
    end
    local spec = CHEATS[cheatKey]
    if not spec then return false, "triche inconnue" end
    if not speciesListOk(cfg.partyCount) then return false, "partie non chargée" end
    if spec.money then
        w8(cfg.money, MAX_MONEY >> 16)
        w8(cfg.money + 1, MAX_MONEY >> 8)
        w8(cfg.money + 2, MAX_MONEY)
        return true, tostring(MAX_MONEY)
    end
    return giveItem(spec.pocket, spec.item)
end

local function checkCheatRequest()
    local f = io.open(CHEAT_REQUEST_PATH, "r")
    if not f then return end
    local cheatKey = f:read("*l")
    f:close()
    os.remove(CHEAT_REQUEST_PATH)
    if not cheatKey then return end
    local ok, result, detail = pcall(runCheat, (cheatKey:gsub("%s+", "")))
    local out
    if not ok then out = "error:" .. tostring(result)
    elseif result then out = "ok:" .. tostring(detail or "")
    else out = "error:" .. tostring(detail or "échec") end
    local tmp = CHEAT_RESULT_PATH .. ".tmp"
    local rf = io.open(tmp, "w")
    if rf then
        rf:write(out)
        rf:close()
        os.remove(CHEAT_RESULT_PATH)
        os.rename(tmp, CHEAT_RESULT_PATH)
    end
end

local function writeSnapshot()
    cfg = currentConfig()
    wram = emu.memory and emu.memory.wram
    local parts = {}
    if cfg and wram then
        local player = readParty(cfg.partyCount)
        local enemy, kind = readEnemy()
        table.insert(parts, '"game":"GEN2:' .. cfg.key .. '"')
        table.insert(parts, '"gen":2')
        table.insert(parts, string.format('"frame":%d,"rng":%s', emu:currentFrame(), tostring(rng.add ~= nil)))
        if #player > 0 then
            table.insert(parts, string.format('"pos":{"x":%d,"y":%d,"mapGroup":%d,"mapNum":%d}',
                r8(cfg.mapGroup + 3), r8(cfg.mapGroup + 2), r8(cfg.mapGroup), r8(cfg.mapGroup + 1)))
            if COOP_LOOK then
                table.insert(parts, string.format('"look":[%d,%d,%d]', COOP_LOOK[1], COOP_LOOK[2], COOP_LOOK[3]))
            end
        end
        table.insert(parts, '"tod":' .. r8(cfg.timeOfDay))
        if kind then
            local bt = r8(cfg.battleType)
            table.insert(parts, '"fish":' .. tostring(bt == 4) .. ',"contest":' .. tostring(bt == 6))
        end
        table.insert(parts, '"battle":' .. (kind and ('"' .. kind .. '"') or "null"))
        table.insert(parts, '"player":[' .. table.concat(player, ",") .. "]")
        table.insert(parts, '"expAll":' .. tostring(expAllOn()))
        table.insert(parts, '"enemy":[' .. table.concat(enemy, ",") .. "]")
        local balls = {}
        local nb = r8(cfg.numBalls)
        if nb <= POCKETS.balls.cap then
            for i = 0, nb - 1 do
                local id, qty = r8(cfg.numBalls + 1 + i * 2), r8(cfg.numBalls + 2 + i * 2)
                if id ~= 0 and id ~= 0xFF and qty >= 1 and qty <= 99 then
                    table.insert(balls, string.format("[%d,%d]", id, qty))
                end
            end
            table.insert(parts, '"balls":[' .. table.concat(balls, ",") .. "]")
        end
        local hex = {}
        for i = 0, 31 do hex[#hex + 1] = string.format("%02x", r8(cfg.caught + i)) end
        table.insert(parts, '"owned":"' .. table.concat(hex) .. '"')
    else
        table.insert(parts, '"game":"?"')
        table.insert(parts, '"player":[]')
        table.insert(parts, '"enemy":[]')
    end
    local f = io.open(OUT_PATH, "w")
    if f then
        f:write("{" .. table.concat(parts, ",") .. "}")
        f:close()
    end
end

local function realtimeBudget(b)
    local now = os.time()
    if now ~= b.second then b.second, b.used = now, 0 end
    if b.used >= b.per then return false end
    b.used = b.used + 1
    return true
end
local PUBLISH_BUDGET = {per = 8, used = 0}
local LOCK_BUDGET = {per = 15, used = 0}

local socialInputLocked = false
local socialFrameCount = 0
callbacks:add("frame", function()
    socialFrameCount = socialFrameCount + 1
    if socialFrameCount % 4 == 0 and realtimeBudget(LOCK_BUDGET) then
        local lock = io.open("C:/pkmn/mgba_social_input.lock", "r")
        if lock then
            local stamp = tonumber(lock:read("a"))
            lock:close()
            if stamp then socialInputLocked = math.abs(os.time() - stamp) <= 5 end
        else
            socialInputLocked = false
        end
        if socialInputLocked then emu:setKeys(0) end
    end
end)
callbacks:add("keysRead", function()
    if socialInputLocked then emu:setKeys(0) end
end)

local frameCount = 0
callbacks:add("frame", function()
    frameCount = frameCount + 1
    if frameCount % 15 == 0 and realtimeBudget(PUBLISH_BUDGET) then
        local ok, err = pcall(writeSnapshot)
        if not ok then console:log("Error: " .. tostring(err)) end
        pcall(checkCheatRequest)
    end
end)

local COOP_STEP = 16
local COOP_ORIGIN_X, COOP_ORIGIN_Y, COOP_HEAD = 64, 60, 0
local COOP_HEIGHT = 16
local COOP_FROM_VRAM = true
local COOP_SCROLL = true

local function coopLocal()
    cfg = currentConfig()
    wram = emu.memory and emu.memory.wram
    if not cfg or not wram or inBattle() then return nil end
    if r8(cfg.partyCount) == 0 then return nil end
    return r8(cfg.mapGroup + 3), r8(cfg.mapGroup + 2), r8(cfg.mapGroup), r8(cfg.mapGroup + 1)
end

local coopPlayer = {addr = nil}
local COOP_G2_FACES = {[0] = 1, [4] = 2, [8] = 3, [12] = 4}

local function coopLook(x, y)
    local a = coopPlayer.addr
    if not a or r8(a + 0x10) ~= x + 4 or r8(a + 0x11) ~= y + 4 then
        a = nil
        for _, b in ipairs({0xD4D6, 0xD1FD}) do
            if r8(b + 0x10) == x + 4 and r8(b + 0x11) == y + 4 and r8(b) > 0 then a = b break end
        end
        coopPlayer.addr = a
        if not a then return 0, 0 end
    end
    return r8(a), COOP_G2_FACES[r8(a + 8) & 0x0C] or 0
end

local function coopObjPalette(index)
    local colors = {}
    local saved = emu:read8(0xFF6A)
    for c = 1, 3 do
        emu:write8(0xFF6A, index * 8 + c * 2)
        local lo = emu:read8(0xFF6B)
        emu:write8(0xFF6A, index * 8 + c * 2 + 1)
        local hi = emu:read8(0xFF6B)
        local v = lo | (hi << 8)
        local r, g, b = v & 31, (v >> 5) & 31, (v >> 10) & 31
        colors[c] = 0xFF000000 | (((r << 3) | (r >> 2)) << 16) | (((g << 3) | (g >> 2)) << 8) | ((b << 3) | (b >> 2))
    end
    emu:write8(0xFF6A, saved)
    return colors
end

local function coopMirror(source)
    local out = image.new(source.width, source.height)
    for y = 0, source.height - 1 do
        for x = 0, source.width - 1 do
            out:setPixel(source.width - 1 - x, y, source:getPixel(x, y))
        end
    end
    return out
end

local function coopFramesFromRom(sprite, tableOffset)
    local rom = emu.memory.cart0
    if not rom or not tableOffset or sprite < 1 then return nil end
    local e = tableOffset + 6 * (sprite - 1)
    local ptr = rom:read8(e) | (rom:read8(e + 1) << 8)
    local length, bank, kind, pal = rom:read8(e + 2), rom:read8(e + 3), rom:read8(e + 4), rom:read8(e + 5)
    if ptr < 0x4000 or ptr >= 0x8000 or length == 0 then return nil end
    local base = bank * 0x4000 + ptr - 0x4000
    local palette = coopObjPalette(pal & 7)
    local function frame(n)
        local out = image.new(16, 16)
        local order = {{0, 0}, {8, 0}, {0, 8}, {8, 8}}
        for k = 0, 3 do
            local o = base + (n * 4 + k) * 16
            local ox, oy = order[k + 1][1], order[k + 1][2]
            for r = 0, 7 do
                local lo, hi = rom:read8(o + 2 * r), rom:read8(o + 2 * r + 1)
                for c = 0, 7 do
                    local index = ((lo >> (7 - c)) & 1) | (((hi >> (7 - c)) & 1) << 1)
                    if index > 0 then out:setPixel(ox + c, oy + r, palette[index]) end
                end
            end
        end
        return out
    end
    local frames = length // 64
    local down, up, side = frame(0), frame(math.min(1, frames - 1)), frame(math.min(2, frames - 1))
    local downStep, upStep, sideStep = down, up, side
    if kind == 1 then
        downStep, upStep, sideStep = frame(3), frame(4), frame(5)
    end
    local sideFlip, sideStepFlip = coopMirror(side), coopMirror(sideStep)
    return {down = {down, downStep, coopMirror(downStep)}, up = {up, upStep, coopMirror(upStep)},
            left = {side, sideStep, sideStep}, right = {sideFlip, sideStepFlip, sideStepFlip},
            width = 16, height = 16}
end

local function coopTileBits(tile, bank)
    local vram = emu.memory.vram
    local previous = nil
    if bank == 1 then
        previous = emu:read8(0xFF4F) & 1
        emu:write8(0xFF4F, 1)
    end
    local m = {}
    for r = 0, 7 do
        local lo, hi = vram:read8(tile * 16 + 2 * r), vram:read8(tile * 16 + 2 * r + 1)
        for c = 0, 7 do
            m[r * 8 + c] = ((lo >> (7 - c)) & 1) | (((hi >> (7 - c)) & 1) << 1)
        end
    end
    if previous ~= nil then emu:write8(0xFF4F, previous) end
    return m
end

local function coopMask(sx, sy, w, h)
    local oam, vram = emu.memory.oam, emu.memory.vram
    if not oam or not vram then return nil, "" end
    local lcdc = emu:read8(0xFF40)
    local mask = {}
    local any = false
    if (lcdc & 0x20) ~= 0 then
        local wy, wx = emu:read8(0xFF4A), emu:read8(0xFF4B) - 7
        for yy = math.max(sy, wy), sy + h - 1 do
            for xx = math.max(sx, wx), sx + w - 1 do
                mask[(yy - sy) * 32 + (xx - sx)] = true
                any = true
            end
        end
    end
    local tall = (lcdc & 0x04) ~= 0
    local sh = tall and 16 or 8
    for i = 0, 39 do
        local y, x = oam:read8(4 * i) - 16, oam:read8(4 * i + 1) - 8
        local t, a = oam:read8(4 * i + 2), oam:read8(4 * i + 3)
        if y > sy + 4 and x < sx + w and x + 8 > sx and y < sy + h and y + sh > sy
                and (a & 0x80) == 0 then
            if tall then t = t & 0xFE end
            local bank = (a & 0x08) ~= 0 and 1 or 0
            for part = 0, sh // 8 - 1 do
                local tile = coopTileBits(t + part, bank)
                for r = 0, 7 do
                    local ry = part * 8 + r
                    local yy = y + ((a & 0x40) ~= 0 and (sh - 1 - ry) or ry)
                    if yy >= sy and yy < sy + h then
                        for c = 0, 7 do
                            local xx = x + ((a & 0x20) ~= 0 and (7 - c) or c)
                            if xx >= sx and xx < sx + w and tile[r * 8 + c] > 0 then
                                mask[(yy - sy) * 32 + (xx - sx)] = true
                                any = true
                            end
                        end
                    end
                end
            end
        end
    end
    if not any then return nil, "" end
    local rows = {}
    for yy = 0, h - 1 do
        local bits = 0
        for xx = 0, w - 1 do
            if mask[yy * 32 + xx] then bits = bits | (1 << xx) end
        end
        rows[#rows + 1] = bits
    end
    return mask, table.concat(rows, ",")
end
local COOP_PATH = "C:/pkmn/mgba_coop_partners.txt"
local COOP_HIDDEN = -256
local coop = {stamp = nil, map = nil, sheet = nil, frames = nil, framesKey = nil, partners = {}, frame = 0, me = nil, retired = {},
              sheets = {}, romFrames = {}, table = nil, track = nil}
COOP_LOOK = nil

local function coopFlip(source)
    local w, h = source.width, source.height
    local out = image.new(w, h)
    for y = 0, h - 1 do
        for x = 0, w - 1 do
            out:setPixel(w - 1 - x, y, source:getPixel(x, y))
        end
    end
    return out
end

local function coopCrop(source, left, top, w, h)
    local out = image.new(w, h)
    for y = 0, h - 1 do
        for x = 0, w - 1 do
            out:setPixel(x, y, source:getPixel(left + x, top + y))
        end
    end
    return out
end

local function coopFramesFromSheet(path, width, run)
    local sheet = image.load(path)
    if not sheet then return nil end
    width = width or 16
    local count = sheet.width // width
    local base = (run and count >= 18) and 9 or 0
    if count < base + 9 then return nil end
    local f = {}
    for i = 0, 8 do f[i] = coopCrop(sheet, width * (base + i), 0, width, sheet.height) end
    local l1, l2, l3 = f[2], f[7], f[8]
    return {down = {f[0], f[3], f[4]}, up = {f[1], f[5], f[6]}, left = {l1, l2, l3},
            right = {coopFlip(l1), coopFlip(l2), coopFlip(l3)}, width = width, height = sheet.height}
end

local function coopSheetFrames(path, width, run)
    local key = path .. "|" .. tostring(run)
    local cached = coop.sheets[key]
    if cached == nil then
        cached = coopFramesFromSheet(path, width, run) or (run and coopFramesFromSheet(path, width, false)) or false
        coop.sheets[key] = cached
    end
    return cached or nil
end

local function coopGbTile(tile, bank)
    local vram = emu.memory.vram
    local base = tile * 16
    local previous = nil
    if bank == 1 then
        previous = emu:read8(0xFF4F) & 1
        emu:write8(0xFF4F, 1)
    end
    local m = {}
    for r = 0, 7 do
        local lo, hi = vram:read8(base + 2 * r), vram:read8(base + 2 * r + 1)
        for c = 0, 7 do
            m[r * 8 + c] = ((lo >> (7 - c)) & 1) | (((hi >> (7 - c)) & 1) << 1)
        end
    end
    if previous ~= nil then emu:write8(0xFF4F, previous) end
    return m
end

local function coopFramesFromVram()
    local oam = emu.memory.oam
    if not oam or not emu.memory.vram then return nil end
    local shot = emu:screenshotToImage()
    local votes = {{}, {}, {}}
    local seen = false
    local bank = 0
    for i = 0, 39 do
        local y, x = oam:read8(4 * i) - 16, oam:read8(4 * i + 1) - 8
        local t, a = oam:read8(4 * i + 2), oam:read8(4 * i + 3)
        if t < 12 and (a & 0x80) == 0 and x >= 56 and x <= 80 and y >= 52 and y <= 76 then
            seen = true
            bank = (a & 0x08) ~= 0 and 1 or 0
            local tile = coopGbTile(t, bank)
            for r = 0, 7 do
                for c = 0, 7 do
                    local rr = (a & 0x40) ~= 0 and 7 - r or r
                    local cc = (a & 0x20) ~= 0 and 7 - c or c
                    local index = tile[rr * 8 + cc]
                    if index > 0 then
                        local color = shot:getPixel(x + c, y + r)
                        votes[index][color] = (votes[index][color] or 0) + 1
                    end
                end
            end
        end
    end
    if not seen then return nil end
    local fallback = {0xFF888888, 0xFF444444, 0xFF101010}
    local palette = {}
    for index = 1, 3 do
        local best, count = fallback[index], 0
        for color, n in pairs(votes[index]) do
            if n > count then best, count = color, n end
        end
        palette[index] = best | 0xFF000000
    end
    local function frame(base)
        local out = image.new(16, 16)
        local order = {{0, 0}, {8, 0}, {0, 8}, {8, 8}}
        for k = 0, 3 do
            local tile = coopGbTile(base + k, bank)
            local ox, oy = order[k + 1][1], order[k + 1][2]
            for r = 0, 7 do
                for c = 0, 7 do
                    local index = tile[r * 8 + c]
                    if index > 0 then out:setPixel(ox + c, oy + r, palette[index]) end
                end
            end
        end
        return out
    end
    local down, up, side = frame(0), frame(4), frame(8)
    local downFlip, upFlip, sideFlip = coopFlip(down), coopFlip(up), coopFlip(side)
    return {down = {down, down, downFlip}, up = {up, up, upFlip}, left = {side, side, side},
            right = {sideFlip, sideFlip, sideFlip}}
end

local function coopRead()
    local f = io.open(COOP_PATH, "r")
    local text = f and f:read("a")
    if f then f:close() end
    if not text then
        coop.readMiss = (coop.readMiss or 0) + 1
        if coop.readMiss < 15 then return end
        coop.stamp, coop.map, coop.collide = nil, nil, false
        for _, p in pairs(coop.partners) do p.gone = true end
        return
    end
    coop.readMiss = 0
    if text == coop.stamp then return end
    coop.stamp = text
    local present = {}
    coop.map = nil
    coop.collide = false
    for line in text:gmatch("[^\n]+") do
        local fields = {}
        for field in (line .. "\t"):gmatch("([^\t]*)\t") do table.insert(fields, field) end
        if fields[1] == "M" then
            coop.map = {tonumber(fields[2]), tonumber(fields[3])}
        elseif fields[1] == "S" and fields[2] ~= coop.sheet then
            coop.sheet = fields[2]
            coop.frames = nil
        elseif fields[1] == "C" then
            coop.collide = fields[2] == "1"
        elseif fields[1] == "T" then
            coop.table = tonumber(fields[2])
        elseif fields[1] == "P" then
            local peer = fields[2]
            local p = coop.partners[peer]
            local tx, ty = tonumber(fields[3]), tonumber(fields[4])
            if not p then
                p = {px = tx, py = ty, facing = "down", travel = 0, layers = {}, shown = nil}
                coop.partners[peer] = p
            end
            if p.tx and (p.tx ~= tx or p.ty ~= ty) then
                local moved = math.abs(tx - p.tx) + math.abs(ty - p.ty)
                local rate = moved <= 10 and math.min(0.5, moved / math.max(1, coop.frame - (p.tAt or coop.frame))) or nil
                if rate then p.vel = p.vel and (p.vel * 0.6 + rate * 0.4) or rate end
                p.tAt = coop.frame
            elseif not p.tAt then
                p.tAt = coop.frame
            end
            p.tx, p.ty, p.gone, p.battle = tx, ty, false, fields[5] == "1"
            p.look, p.face, p.gait = tonumber(fields[7] or "") or 0, tonumber(fields[8] or "") or 0, tonumber(fields[9] or "") or 0
            p.sheet, p.sheetW = (fields[10] and fields[10] ~= "") and fields[10] or nil, tonumber(fields[11] or "") or 16
            if fields[6] and fields[6] ~= "" and fields[6] ~= p.namePath then
                p.namePath = fields[6]
                p.nameCache = p.nameCache or {}
                local cached = p.nameCache[fields[6]]
                if not cached then
                    local img = image.load(fields[6])
                    if img then
                        local layer = canvas:newLayer(img.width, img.height)
                        local target = layer.image
                        target:drawImage(img, 0, 0)
                        layer:update()
                        layer:setPosition(COOP_HIDDEN, COOP_HIDDEN)
                        cached = {layer, target, img}
                        p.nameCache[fields[6]] = cached
                    end
                end
                if cached then
                    if p.nameLayer and p.nameLayer ~= cached[1] then
                        p.nameLayer:setPosition(COOP_HIDDEN, COOP_HIDDEN)
                    end
                    p.nameLayer, p.nameImage, p.nameSource = cached[1], cached[2], cached[3]
                    p.nameW, p.nameH = cached[3].width, cached[3].height
                    p.nameVisible = false
                end
            end
            present[peer] = true
        end
    end
    for peer, p in pairs(coop.partners) do
        if not present[peer] then p.gone = true end
    end
end

local function coopHide(p)
    if p.shown then
        p.shown:setPosition(COOP_HIDDEN, COOP_HIDDEN)
        p.shown = nil
    end
    if p.nameLayer and p.nameVisible then
        p.nameLayer:setPosition(COOP_HIDDEN, COOP_HIDDEN)
        p.nameVisible = false
    end
end

local function coopHideAll()
    for _, p in pairs(coop.partners) do coopHide(p) end
end

local function coopTrack(x, y)
    if x == nil then
        COOP_LOOK = nil
        return
    end
    local look, face = coopLook(x, y)
    local t = coop.track
    if not t or t.x ~= x or t.y ~= y then
        local gap = t and (coop.frame - t.at) or 99
        coop.track = {x = x, y = y, at = coop.frame, gap = gap}
        t = coop.track
    end
    local gait = (coop.frame - t.at <= 20 and t.gap <= 11) and 1 or 0
    COOP_LOOK = {look or 0, face or 0, gait}
end

local COOP_FACES = {"down", "up", "left", "right"}

local function coopPartnerFrames(p)
    if p.sheet then
        local f = coopSheetFrames(p.sheet, p.sheetW, p.gait == 1)
        if f then return f end
    end
    if p.look and p.look > 0 and coop.table and coopFramesFromRom then
        local key = tostring(coop.table) .. ":" .. tostring(p.look)
        local f = coop.romFrames[key]
        if f == nil then
            f = coopFramesFromRom(p.look, coop.table) or false
            coop.romFrames[key] = f
        end
        if f then return f end
    end
    return coop.frames
end

local function coopStep()
    coop.frame = coop.frame + 1
    if not canvas or not image then return end
    if coop.frame % 4 == 1 then coopRead() end
    local x, y, group, num = coopLocal()
    coopTrack(x, y)
    local any = false
    for _, p in pairs(coop.partners) do if not p.gone and not p.battle then any = true end end
    if not any or x == nil or not coop.map or coop.map[1] ~= group or coop.map[2] ~= num then
        coop.me = nil
        coopHideAll()
        return
    end
    local me = coop.me
    if not me or me.group ~= group or me.num ~= num or math.abs(me.x - x) + math.abs(me.y - y) > 1 then
        me = {x = x, y = y, fx = x, fy = y, start = coop.frame, dur = COOP_STEP, last = coop.frame, group = group, num = num,
              ax = 0, ay = 0, still = 0}
        if COOP_SCROLL then me.scx, me.scy = emu:read8(0xFF43), emu:read8(0xFF42) end
        if COOP_FROM_VRAM and not coop.sheet then coop.frames = nil end
        coop.me = me
    end
    local camX, camY
    if COOP_SCROLL then
        local scx, scy = emu:read8(0xFF43), emu:read8(0xFF42)
        local sdx = ((scx - me.scx + 128) % 256) - 128
        local sdy = ((scy - me.scy + 128) % 256) - 128
        me.scx, me.scy = scx, scy
        if math.abs(sdx) <= 4 and math.abs(sdy) <= 4 and (sdx ~= 0 or sdy ~= 0) then
            me.ax, me.ay, me.still = me.ax + sdx, me.ay + sdy, 0
        else
            me.still = me.still + 1
        end
        if me.x ~= x or me.y ~= y then
            me.ax, me.ay = me.ax - (x - me.x) * 16, me.ay - (y - me.y) * 16
            me.x, me.y = x, y
        end
        if me.still > 24 then me.ax, me.ay = 0, 0 end
        me.ax = math.max(-16, math.min(16, me.ax))
        me.ay = math.max(-16, math.min(16, me.ay))
        camX, camY = me.x + me.ax / 16, me.y + me.ay / 16
    else
        if me.x ~= x or me.y ~= y then
            local gap = coop.frame - me.last
            local t0 = math.min(1, (coop.frame - me.start) / me.dur)
            me.dur = (gap >= 3 and gap <= COOP_STEP) and gap or COOP_STEP
            me.fx, me.fy = me.fx + (me.x - me.fx) * t0, me.fy + (me.y - me.fy) * t0
            me.x, me.y, me.start, me.last = x, y, coop.frame, coop.frame
        end
        local t = math.min(1, (coop.frame - me.start) / me.dur)
        camX, camY = me.fx + (me.x - me.fx) * t, me.fy + (me.y - me.fy) * t
    end
    if not coop.frames then
        if coop.frame < (coop.retry or 0) then
            coopHideAll()
            return
        end
        coop.retry = coop.frame + 30
        if coop.sheet then
            coop.frames = coopFramesFromSheet(coop.sheet)
        elseif COOP_FROM_VRAM then
            coop.frames = coopFramesFromVram()
        end
        if not coop.frames then
            coopHideAll()
            return
        end
    end
    for peer, p in pairs(coop.partners) do
        if p.gone or p.battle then
            coopHide(p)
        else
            local dx, dy = p.tx - p.px, p.ty - p.py
            local distance = math.abs(dx) + math.abs(dy)
            local moving = distance > 0.001
            if distance > 10 then
                p.px, p.py, moving = p.tx, p.ty, false
            elseif moving then
                local vel = (p.vel and coop.frame - (p.tAt or 0) <= 60) and p.vel or 0
                local speed = math.max(1 / COOP_STEP, vel * 1.15, distance / 24)
                if math.abs(dx) > 0.001 then
                    local s = math.min(speed, math.abs(dx))
                    p.px = p.px + (dx > 0 and s or -s)
                    p.facing = dx > 0 and "right" or "left"
                    p.travel = p.travel + s
                else
                    local s = math.min(speed, math.abs(dy))
                    p.py = p.py + (dy > 0 and s or -s)
                    p.facing = dy > 0 and "down" or "up"
                    p.travel = p.travel + s
                end
            end
            local index = 1
            if moving then
                local phase = math.floor(p.travel * 2) % 4
                index = phase == 0 and 2 or (phase == 2 and 3 or 1)
            elseif COOP_FACES[p.face] then
                p.facing = COOP_FACES[p.face]
            end
            local frames = coopPartnerFrames(p) or coop.frames
            local img = frames[p.facing][index]
            local fw = frames.width or 16
            local fh = frames.height or COOP_HEIGHT
            local sx = math.floor(COOP_ORIGIN_X + (p.px - camX) * 16 + 0.5) - (fw - 16) // 2
            local sy = math.floor(COOP_ORIGIN_Y + (p.py - camY) * 16 + 0.5) + COOP_HEIGHT - fh
            if not p.layer then
                p.layer = canvas:newLayer(32, 32)
                if p.layer then
                    p.layerImage = p.layer.image
                    p.layer:setPosition(COOP_HIDDEN, COOP_HIDDEN)
                end
            end
            if p.layer then
                local mask, maskKey = nil, ""
                if coopMask then mask, maskKey = coopMask(sx, sy, fw, fh) end
                local stamp = tostring(frames) .. "|" .. p.facing .. "|" .. index .. "|" .. maskKey
                if stamp ~= p.layerStamp then
                    local target = p.layerImage
                    local keep = COOP_KEEP_DRAWN and image.new(32, 32) or nil
                    for yy = 0, 31 do
                        for xx = 0, 31 do
                            local c = 0
                            if xx < fw and yy < fh and not (mask and mask[yy * 32 + xx]) then
                                c = img:getPixel(xx, yy)
                            end
                            target:setPixel(xx, yy, c)
                            if keep and c ~= 0 then keep:setPixel(xx, yy, c) end
                        end
                    end
                    p.drawn = keep
                    p.layer:update()
                    p.layerStamp = stamp
                end
                p.layer:setPosition(sx, sy)
                p.shown = p.layer
            end
            p.sx, p.sy = sx, sy
            if p.nameLayer then
                p.nx, p.ny = sx + fw // 2 - p.nameW // 2, sy + (frames.height or COOP_HEIGHT) - COOP_HEIGHT + COOP_HEAD - p.nameH - 1
                p.nameLayer:setPosition(p.nx, p.ny)
                p.nameVisible = true
            end
        end
    end
end

local COOP_DIRS = {{16, 1, 0, 4}, {32, -1, 0, 3}, {64, 0, -1, 2}, {128, 0, 1, 1}}

local function coopBlocked(keys)
    local me = coop.me
    if not coop.collide or not me then return 0 end
    local face = COOP_LOOK and COOP_LOOK[2] or 0
    local blocked = 0
    for _, d in ipairs(COOP_DIRS) do
        if keys & d[1] ~= 0 and (face == 0 or face == d[4]) then
            local tx, ty = me.x + d[2], me.y + d[3]
            for _, p in pairs(coop.partners) do
                if not p.gone and not p.battle and p.tx and ((p.tx == tx and p.ty == ty)
                        or (math.floor(p.px + 0.5) == tx and math.floor(p.py + 0.5) == ty)) then
                    blocked = blocked | d[1]
                end
            end
        end
    end
    return blocked
end

local COOP_TALK_LOCK = {CRYSTAL = 0xD437, GOLD = 0xD15E, SILVER = 0xD15E}
local COOP_TALK_PATH = "C:/pkmn/mgba_coop_talk.txt"
local coopTalkState = {held = false, swallow = false}
local COOP_LOCK_PATH = "C:/pkmn/mgba_coop_lock.txt"
local coopLock = {calls = 0, on = false}

local function coopLocked()
    coopLock.calls = coopLock.calls + 1
    if coopLock.calls % 15 == 1 then
        local f = io.open(COOP_LOCK_PATH, "r")
        local stamp = f and tonumber(f:read("a"))
        if f then f:close() end
        coopLock.on = stamp ~= nil and math.abs(os.time() - stamp) <= 4
    end
    return coopLock.on
end

local function coopTalk(keys)
    if keys & 1 == 0 then
        coopTalkState.held, coopTalkState.swallow = false, false
        return 0
    end
    if coopTalkState.held then return coopTalkState.swallow and 1 or 0 end
    coopTalkState.held, coopTalkState.swallow = true, false
    local me = coop.me
    local face = COOP_LOOK and COOP_LOOK[2] or 0
    if not me or face == 0 then return 0 end
    local lockAddr = cfg and COOP_TALK_LOCK[cfg.key]
    if not lockAddr or not wram or r8(lockAddr) ~= 0 or inBattle() then return 0 end
    for _, d in ipairs(COOP_DIRS) do
        if d[4] == face then
            local tx, ty = me.x + d[2], me.y + d[3]
            for peer, p in pairs(coop.partners) do
                if not p.gone and not p.battle and p.tx and ((p.tx == tx and p.ty == ty)
                        or (math.floor(p.px + 0.5) == tx and math.floor(p.py + 0.5) == ty)) then
                    local f = io.open(COOP_TALK_PATH, "w")
                    if f then f:write(tostring(peer)) f:close() end
                    coopTalkState.swallow = true
                    return 1
                end
            end
        end
    end
    return 0
end

callbacks:add("keysRead", function()
    local okLock, locked = pcall(coopLocked)
    if okLock and locked then
        coopTalkState.held, coopTalkState.swallow = true, true
        emu:setKeys(0)
        return
    end
    local ok, keys = pcall(emu.getKeys, emu)
    if not ok or keys == 0 then
        if ok then pcall(coopTalk, 0) end
        return
    end
    local okBlock, blocked = pcall(coopBlocked, keys)
    if not okBlock then blocked = 0 end
    local okTalk, talk = pcall(coopTalk, keys)
    if okTalk then blocked = blocked | talk end
    if blocked ~= 0 then emu:setKeys(keys & ~blocked) end
end)

callbacks:add("frame", function()
    local ok, err = pcall(coopStep)
    if not ok and not coop.error then
        coop.error = true
        COOP_ERR = tostring(err)
        console:log("Coop: " .. COOP_ERR)
    end
end)

console:log("Gen2 bridge loaded.")
