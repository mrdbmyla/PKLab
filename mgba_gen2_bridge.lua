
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

local function runCheat(cheatKey)
    if cheatKey == "savestate1" then return emu:saveStateSlot(1), "" end
    if cheatKey == "loadstate1" then return emu:loadStateSlot(1), "" end
    if not cfg then return false, "jeu non pris en charge" end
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
    local rf = io.open(CHEAT_RESULT_PATH, "w")
    if rf then rf:write(out) rf:close() end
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
        if #player > 0 then
            table.insert(parts, string.format('"pos":{"x":%d,"y":%d,"mapGroup":%d,"mapNum":%d}',
                r8(cfg.mapGroup + 3), r8(cfg.mapGroup + 2), r8(cfg.mapGroup), r8(cfg.mapGroup + 1)))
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

local socialInputLocked = false
callbacks:add("frame", function()
    local lock = io.open("C:/pkmn/mgba_social_input.lock", "r")
    socialInputLocked = lock ~= nil
    if lock then
        lock:close()
        emu:setKeys(0)
    end
end)
callbacks:add("keysRead", function()
    if socialInputLocked then emu:setKeys(0) end
end)

local frameCount = 0
local lastWrite = -1
callbacks:add("frame", function()
    frameCount = frameCount + 1
    if frameCount % 15 == 0 then
        local now = os.clock()
        if now - lastWrite >= 0.2 then
            lastWrite = now
            local ok, err = pcall(writeSnapshot)
            if not ok then console:log("Error: " .. tostring(err)) end
            pcall(checkCheatRequest)
        end
    end
end)

console:log("Gen2 bridge loaded.")
