
local SUBSTRUCT_ORDERS = {
    "GAEM","GAME","GEAM","GEMA","GMAE","GMEA",
    "AGEM","AGME","AEGM","AEMG","AMGE","AMEG",
    "EGAM","EGMA","EAGM","EAMG","EMGA","EMAG",
    "MGAE","MGEA","MAGE","MAEG","MEGA","MEAG",
}

local GEN3_TO_NATIONAL = {
    [277]=252,[278]=253,[279]=254,[280]=255,[281]=256,[282]=257,[283]=258,[284]=259,
    [285]=260,[286]=261,[287]=262,[288]=263,[289]=264,[290]=265,[291]=266,[292]=267,
    [293]=268,[294]=269,[295]=270,[296]=271,[297]=272,[298]=273,[299]=274,[300]=275,
    [301]=290,[302]=291,[303]=292,[304]=276,[305]=277,[306]=285,[307]=286,[308]=327,
    [309]=278,[310]=279,[311]=283,[312]=284,[313]=320,[314]=321,[315]=300,[316]=301,
    [317]=352,[318]=343,[319]=344,[320]=299,[321]=324,[322]=302,[323]=339,[324]=340,
    [325]=370,[326]=341,[327]=342,[328]=349,[329]=350,[330]=318,[331]=319,[332]=328,
    [333]=329,[334]=330,[335]=296,[336]=297,[337]=309,[338]=310,[339]=322,[340]=323,
    [341]=363,[342]=364,[343]=365,[344]=331,[345]=332,[346]=361,[347]=362,[348]=337,
    [349]=338,[350]=298,[351]=325,[352]=326,[353]=311,[354]=312,[355]=303,[356]=307,
    [357]=308,[358]=333,[359]=334,[360]=360,[361]=355,[362]=356,[363]=315,[364]=287,
    [365]=288,[366]=289,[367]=316,[368]=317,[369]=357,[370]=293,[371]=294,[372]=295,
    [373]=366,[374]=367,[375]=368,[376]=359,[377]=353,[378]=354,[379]=336,[380]=335,
    [381]=369,[382]=304,[383]=305,[384]=306,[385]=351,[386]=313,[387]=314,[388]=345,
    [389]=346,[390]=347,[391]=348,[392]=280,[393]=281,[394]=282,[395]=371,[396]=372,
    [397]=373,[398]=374,[399]=375,[400]=376,[401]=377,[402]=378,[403]=379,[404]=382,
    [405]=383,[406]=384,[407]=380,[408]=381,[409]=385,[410]=386,[411]=358,
}

local function gen3ToNational(id)
    if id == nil or id == 0 then return nil end
    if id >= 1 and id <= 251 then return id end
    return GEN3_TO_NATIONAL[id]
end

local function decodeAt(addr)
    local pid = emu:read32(addr)
    if pid == 0 then return nil end
    local otid = emu:read32(addr + 4)
    local storedChecksum = emu:read16(addr + 0x1C)
    local key = (otid ~ pid) & 0xFFFFFFFF

    local sum = 0
    local decWords16 = {}
    for i = 0, 11 do
        local w = emu:read32(addr + 0x20 + i * 4)
        local dw = (w ~ key) & 0xFFFFFFFF
        local lo = dw & 0xFFFF
        local hi = (dw >> 16) & 0xFFFF
        decWords16[i * 2 + 1] = lo
        decWords16[i * 2 + 2] = hi
        sum = (sum + lo + hi) & 0xFFFFFFFF
    end
    if (sum & 0xFFFF) ~= storedChecksum then return nil end

    local order = SUBSTRUCT_ORDERS[(pid % 24) + 1]
    local growthStart = (order:find("G") - 1) * 6
    local miscStart = (order:find("M") - 1) * 6
    local atkStart = (order:find("A") - 1) * 6
    local moves = {}
    for k = 1, 4 do moves[k] = decWords16[atkStart + k] end
    local pp = {
        decWords16[atkStart + 5] & 0xFF, (decWords16[atkStart + 5] >> 8) & 0xFF,
        decWords16[atkStart + 6] & 0xFF, (decWords16[atkStart + 6] >> 8) & 0xFF,
    }
    local speciesInternal = decWords16[growthStart + 1]
    local species = gen3ToNational(speciesInternal)
    if species == nil then return nil end

    local ivLo = decWords16[miscStart + 3]
    local ivHi = decWords16[miscStart + 4]
    local ivWord = (ivLo | (ivHi << 16)) & 0xFFFFFFFF
    local abilitySlot = (ivWord >> 31) & 1
    local ivs = {
        hp = ivWord & 0x1F,
        atk = (ivWord >> 5) & 0x1F,
        def = (ivWord >> 10) & 0x1F,
        spe = (ivWord >> 15) & 0x1F,
        spa = (ivWord >> 20) & 0x1F,
        spd = (ivWord >> 25) & 0x1F,
    }

    local evStart = (order:find("E") - 1) * 6
    local ev1, ev2, ev3 = decWords16[evStart + 1], decWords16[evStart + 2], decWords16[evStart + 3]
    local evs = {
        hp = ev1 & 0xFF, atk = (ev1 >> 8) & 0xFF, def = ev2 & 0xFF,
        spe = (ev2 >> 8) & 0xFF, spa = ev3 & 0xFF, spd = (ev3 >> 8) & 0xFF,
    }

    local level = emu:read8(addr + 0x54)
    if level < 1 or level > 100 then return nil end
    local hpCur = emu:read16(addr + 0x56)
    local hpMax = emu:read16(addr + 0x58)
    if hpMax < 1 or hpMax > 2000 then return nil end

    return {
        species = species, speciesInternal = speciesInternal, level = level, hpCur = hpCur, hpMax = hpMax,
        pid = pid, otid = otid, abilitySlot = abilitySlot, ivs = ivs, evs = evs, moves = moves, pp = pp,
        status = emu:read32(addr + 0x50),
    }
end

local function readParty(baseAddr)
    local party = {}
    for slot = 0, 5 do
        local mon = decodeAt(baseAddr + slot * 100)
        if mon == nil then break end
        table.insert(party, mon)
    end
    return party
end

local GEN3_CONFIG = {
    EMERALD = {
        codePrefix = "BPE",
        battleFlags = 0x02022FEC, battleText = 0x02022E2C, englishBattleText = true,
        sb1PtrAddr = 0x03005D8C, sb2PtrAddr = 0x03005D90, encKeyOffset = 0xAC,
        partyOffset = 0x238, enemyAddr = 0x02024744, moneyOffset = 0x490, repelVar = 0x139C + 0x42,
        pocketOffset = {items = 0x560, balls = 0x650},
        pocketSlots  = {items = 30,    balls = 16},
    },
    FIRERED = {
        codePrefix = "BPR",
        battleFlags = 0x02022B4C, battleText = 0x0202298C, englishBattleText = true,

        sb1PtrAddr = {0x0300378C, 0x03004F58, 0x03005308},
        encKeyOffset = 0xF20,
        partyOffset = 0x38, enemyAddr = 0x0202402C, moneyOffset = 0x290, repelVar = 0x1000 + 0x40,
        enemyFromParty = -0x258,
        pocketOffset = {items = 0x310, balls = 0x430},
        pocketSlots  = {items = 42,    balls = 13},
    },
    LEAFGREEN = {
        codePrefix = "BPG",
        battleFlags = 0x02022B4C, battleText = 0x0202298C, englishBattleText = true,
        sb1PtrAddr = {0x0300378C, 0x03004F58, 0x03005308},
        encKeyOffset = 0xF20,
        partyOffset = 0x38, enemyAddr = 0x0202402C, moneyOffset = 0x290, repelVar = 0x1000 + 0x40,
        enemyFromParty = -0x258,
        pocketOffset = {items = 0x310, balls = 0x430},
        pocketSlots  = {items = 42,    balls = 13},
    },
    RUBY = {
        codePrefix = "AXV",
        battleFlags = 0x020239F8, battleText = 0x020238CC,
        sb1Fixed = 0x02025734, sb2Fixed = 0x02024EA4, enemyAddr = 0x030045C0,
        partyOffset = 0x238, moneyOffset = 0x490, enemyFromParty = 0x260, repelVar = 0x1340 + 0x42,
        inBattleOffset = 0x43D,
        pocketOffset = {items = 0x560, balls = 0x600},
        pocketSlots  = {items = 20,    balls = 16},
    },
    SAPPHIRE = {
        codePrefix = "AXP",
        battleFlags = 0x020239F8, battleText = 0x020238CC,
        sb1Fixed = 0x02025734, sb2Fixed = 0x02024EA4, enemyAddr = 0x030045C0,
        partyOffset = 0x238, moneyOffset = 0x490, enemyFromParty = 0x260, repelVar = 0x1340 + 0x42,
        inBattleOffset = 0x43D,
        pocketOffset = {items = 0x560, balls = 0x600},
        pocketSlots  = {items = 20,    balls = 16},
    },
}

local gMainAddr = nil
local gMainProbe = nil
local GMAIN_PROBE_FRAMES = 10
local gMainNextProbe = 0

local function isRomPtr(v)
    return v >= 0x08000000 and v < 0x0A000000
end

local function probeGMain(frame)
    if gMainAddr then return end
    if gMainProbe == nil then
        if frame < gMainNextProbe then return end
        local cands = {}
        for a = 0x03000000, 0x03007800, 4 do
            local cb1, vbl = emu:read32(a), emu:read32(a + 0x0C)
            if isRomPtr(emu:read32(a + 4)) and (cb1 == 0 or isRomPtr(cb1)) and (vbl == 0 or isRomPtr(vbl)) then
                cands[a] = {emu:read32(a + 0x20), emu:read32(a + 0x24)}
            end
        end
        gMainProbe = {frame = frame, cands = cands}
        return
    end
    local elapsed = frame - gMainProbe.frame
    if elapsed < GMAIN_PROBE_FRAMES then return end

    local both, secondOnly = {}, {}
    for a, v in pairs(gMainProbe.cands) do
        local d1 = (emu:read32(a + 0x20) - v[1]) & 0xFFFFFFFF
        local d2 = (emu:read32(a + 0x24) - v[2]) & 0xFFFFFFFF
        if d2 >= elapsed - 1 and d2 <= elapsed + 1 then
            if d1 == d2 then
                table.insert(both, a)
            elseif d1 == 0 then
                table.insert(secondOnly, a)
            end
        end
    end
    gMainProbe = nil
    local found = #both > 0 and both or secondOnly
    if #found == 1 then gMainAddr = found[1] else gMainNextProbe = frame + 120 end
end

local function inBattle(cfg)
    if not gMainAddr or not cfg then return nil end
    return ((emu:read8(gMainAddr + (cfg.inBattleOffset or 0x439)) >> 1) & 1) == 1
end

local function currentConfig()
    local code = emu:getGameCode() or ""
    for _, cfg in pairs(GEN3_CONFIG) do
        if code:find(cfg.codePrefix, 1, true) then return cfg end
    end
    return nil
end

local function frlgBlocks(cfg)
    if type(cfg.sb1PtrAddr) ~= "table" then return nil end
    for _, p in ipairs(cfg.sb1PtrAddr) do
        local v1, v2, v3 = emu:read32(p), emu:read32(p + 4), emu:read32(p + 8)
        if v1 >= 0x02000000 and v1 < 0x0203C000 and v1 - v2 == 0xFA4 and v3 - v1 == 0x3DE8 then return v1, v2 end
    end
    return nil
end

local sb1Hist, sb1Pick = nil, nil
local function resolveSaveBlock1(cfg)
    if cfg.sb1Fixed then return cfg.sb1Fixed end
    if type(cfg.sb1PtrAddr) == "number" then
        return emu:read32(cfg.sb1PtrAddr)
    end
    local live = frlgBlocks(cfg)
    if live then return live end

    sb1Hist = sb1Hist or {}
    for _, ptrAddr in ipairs(cfg.sb1PtrAddr) do
        local v = emu:read32(ptrAddr)
        if v >= 0x02000000 and v < 0x0203C000 then
            local sig = emu:read32(v) .. ":" .. emu:read16(v + 4)
            if sb1Hist[v] ~= nil and sb1Hist[v] ~= sig then sb1Pick = v end
            sb1Hist[v] = sig
        end
    end
    if sb1Pick then
        for _, ptrAddr in ipairs(cfg.sb1PtrAddr) do
            if emu:read32(ptrAddr) == sb1Pick then return sb1Pick end
        end
    end

    for _, ptrAddr in ipairs(cfg.sb1PtrAddr) do
        local v = emu:read32(ptrAddr)
        if decodeAt(v + cfg.partyOffset) ~= nil then
            return v
        end
    end

    for _, ptrAddr in ipairs(cfg.sb1PtrAddr) do
        local v = emu:read32(ptrAddr)
        if v >= 0x02000000 and v < 0x0203C000 then
            local x, y = emu:read16(v), emu:read16(v + 2)
            if x < 1000 and y < 1000 and emu:read8(v + 4) <= 42 and (x > 0 or y > 0) then
                return v
            end
        end
    end
    return emu:read32(cfg.sb1PtrAddr[1])
end

local lastGoodOffset = 0x238

local FIXED_PLAYER_ADDR = 0x020244EC

local function findPlayerPartyRaw(saveBlock1)
    local party = readParty(FIXED_PLAYER_ADDR)
    if #party > 0 then return party end
    party = readParty(saveBlock1 + lastGoodOffset)
    if #party > 0 then return party end
    for off = 0x200, 0x280, 4 do
        if off ~= lastGoodOffset then
            party = readParty(saveBlock1 + off)
            if #party > 0 then
                lastGoodOffset = off
                return party
            end
        end
    end
    return {}
end

local lastKnownGoodParty = {}
local emptyStreak = 0
local EMPTY_STREAK_TO_CLEAR = 4

local function findPlayerParty(saveBlock1)
    local party = findPlayerPartyRaw(saveBlock1)
    if #party > 0 then
        lastKnownGoodParty = party
        emptyStreak = 0
        return party
    end
    emptyStreak = emptyStreak + 1
    if emptyStreak >= EMPTY_STREAK_TO_CLEAR then
        lastKnownGoodParty = {}
        return {}
    end
    return lastKnownGoodParty
end

local SAVEBLOCK1_SIZE = 0x4000
local livePartyAddr = nil
local lastLivePartySearch = -1000

local function findLiveParty(cfg, saveBlock1)
    if livePartyAddr and decodeAt(livePartyAddr) then return livePartyAddr end
    livePartyAddr = nil

    if os.clock() - lastLivePartySearch < 2 then return nil end
    lastLivePartySearch = os.clock()
    local pids = {}
    for _, mon in ipairs(readParty(saveBlock1 + cfg.partyOffset)) do pids[mon.pid] = true end
    if next(pids) == nil then

        if cfg.enemyAddr and cfg.enemyFromParty then
            local a = cfg.enemyAddr - cfg.enemyFromParty
            if decodeAt(a) then
                livePartyAddr = a
                return a
            end
        end
        return nil
    end
    local function inSave(a) return a >= saveBlock1 and a < saveBlock1 + SAVEBLOCK1_SIZE end
    for _, range in ipairs({{0x02000000, 0x0203FF9C}, {0x03000000, 0x03007F9C}}) do
        for a = range[1], range[2], 4 do
            if pids[emu:read32(a)] and not inSave(a) and decodeAt(a) then
                local prev = decodeAt(a - 100)
                if not (prev and pids[prev.pid]) then
                    livePartyAddr = a
                    return a
                end
            end
        end
    end
    return nil
end

local GEN3_CHEATS = {
    master_ball = {kind = "items", list = {{item = 1,  qty = 999, pocket = "balls"}}},
    rare_candy  = {kind = "items", list = {{item = 68, qty = 999, pocket = "items"}}},
    money       = {kind = "money"},
}
local MAX_MONEY = 999999
local CHEAT_REQUEST_PATH = "C:/pkmn/gen3_cheat_request.txt"
local CHEAT_RESULT_PATH = "C:/pkmn/gen3_cheat_result.txt"

local function checkKeyCandidate(cfg, saveBlock1, keyLo)
    local base = saveBlock1 + cfg.pocketOffset.items
    for i = 0, cfg.pocketSlots.items - 1 do
        local addr = base + i * 4
        local id = emu:read16(addr)
        local plain = emu:read16(addr + 2) ~ keyLo
        if id == 0 then
            if plain ~= 0 then return false end
        elseif plain < 1 or plain > 99 then
            return false
        end
    end
    return true
end

local function resolveKey(cfg, saveBlock1)
    if checkKeyCandidate(cfg, saveBlock1, 0) then return 0 end
    if not cfg.encKeyOffset then
        return nil
    end
    if cfg.sb2PtrAddr then
        local saveBlock2 = emu:read32(cfg.sb2PtrAddr)
        local key = emu:read32(saveBlock2 + cfg.encKeyOffset)
        if checkKeyCandidate(cfg, saveBlock1, key & 0xFFFF) then return key end
    end
    for addr = 0x03000000, 0x03007FFC, 4 do
        local v = emu:read32(addr)
        if v >= 0x02000000 and v < 0x02040000 then
            local key = emu:read32(v + cfg.encKeyOffset)
            if checkKeyCandidate(cfg, saveBlock1, key & 0xFFFF) then return key end
        end
    end
    return nil
end

local bagCache = {sb1 = nil, key = nil, sb2 = nil}
local bagMiss = {sb1 = nil, at = 0}
local function resolveBag(cfg, saveBlock1)
    if bagCache.sb1 == saveBlock1 and bagCache.key ~= nil and checkKeyCandidate(cfg, saveBlock1, bagCache.key & 0xFFFF) then
        return bagCache.key, bagCache.sb2
    end
    bagCache = {sb1 = saveBlock1, key = nil, sb2 = nil}
    if cfg.sb2Fixed then
        if checkKeyCandidate(cfg, saveBlock1, 0) then bagCache.key, bagCache.sb2 = 0, cfg.sb2Fixed end
    elseif cfg.sb2PtrAddr then
        local sb2 = emu:read32(cfg.sb2PtrAddr)
        local key = emu:read32(sb2 + cfg.encKeyOffset)
        if checkKeyCandidate(cfg, saveBlock1, key & 0xFFFF) then bagCache.key, bagCache.sb2 = key, sb2 end
    elseif cfg.encKeyOffset then
        local _, live2 = frlgBlocks(cfg)
        if live2 then
            local key = emu:read32(live2 + cfg.encKeyOffset)
            if checkKeyCandidate(cfg, saveBlock1, key & 0xFFFF) then bagCache.key, bagCache.sb2 = key, live2 end
            return bagCache.key, bagCache.sb2
        end
        if bagMiss.sb1 == saveBlock1 and math.abs(os.time() - bagMiss.at) < 3 then return nil end
        for addr = 0x03000000, 0x03007FFC, 4 do
            local v = emu:read32(addr)
            if v >= 0x02000000 and v < 0x02040000 then
                local key = emu:read32(v + cfg.encKeyOffset)
                if checkKeyCandidate(cfg, saveBlock1, key & 0xFFFF) then
                    bagCache.key, bagCache.sb2 = key, v
                    break
                end
            end
        end
        if bagCache.key == nil then bagMiss = {sb1 = saveBlock1, at = os.time()} end
    end
    return bagCache.key, bagCache.sb2
end

local function bagJson(cfg, saveBlock1)
    local key, sb2 = resolveBag(cfg, saveBlock1)
    if key == nil then return "" end
    local keyLo = key & 0xFFFF
    local balls = {}
    local base = saveBlock1 + cfg.pocketOffset.balls
    for i = 0, cfg.pocketSlots.balls - 1 do
        local id = emu:read16(base + i * 4)
        local qty = emu:read16(base + i * 4 + 2) ~ keyLo
        if id ~= 0 and qty >= 1 and qty <= 999 then
            table.insert(balls, string.format("[%d,%d]", id, qty))
        end
    end
    local out = ',"balls":[' .. table.concat(balls, ",") .. ']'
    if sb2 then
        local hex = {}
        for i = 0, 48 do
            hex[#hex + 1] = string.format("%02x", emu:read8(sb2 + 0x28 + i))
        end
        out = out .. ',"owned":"' .. table.concat(hex) .. '"'
    end
    return out
end

local function giveBagItem(cfg, saveBlock1, keyLo, pocketName, itemId, addQty)
    local base = saveBlock1 + cfg.pocketOffset[pocketName]
    for i = 0, cfg.pocketSlots[pocketName] - 1 do
        local addr = base + i * 4
        local id = emu:read16(addr)
        local rawQty = emu:read16(addr + 2)
        if id == itemId then
            local plain = (rawQty ~ keyLo) + addQty
            if plain > 99 then plain = 99 end
            emu:write16(addr + 2, plain ~ keyLo)
            return true, plain
        end
        if id == 0 and rawQty == keyLo then
            local plain = addQty
            if plain > 99 then plain = 99 end
            emu:write16(addr, itemId)
            emu:write16(addr + 2, plain ~ keyLo)
            return true, plain
        end
    end
    return false
end

local function giveMoney(cfg, saveBlock1, key)
    if not cfg.moneyOffset then return false end
    local addr = saveBlock1 + cfg.moneyOffset
    emu:write32(addr, MAX_MONEY ~ key)
    return true
end

local function healMon(addr, base)
    local pid = emu:read32(addr)
    local key = (emu:read32(addr + 4) ~ pid) & 0xFFFFFFFF
    local w = {}
    for i = 0, 11 do
        local dw = (emu:read32(addr + 0x20 + i * 4) ~ key) & 0xFFFFFFFF
        w[i * 2 + 1] = dw & 0xFFFF
        w[i * 2 + 2] = (dw >> 16) & 0xFFFF
    end
    local order = SUBSTRUCT_ORDERS[(pid % 24) + 1]
    local g = (order:find("G") - 1) * 6
    local at = (order:find("A") - 1) * 6
    local ups = w[g + 5] & 0xFF
    local pp = {w[at + 5] & 0xFF, (w[at + 5] >> 8) & 0xFF, w[at + 6] & 0xFF, (w[at + 6] >> 8) & 0xFF}
    for k = 1, 4 do
        local b = base[w[at + k]]
        if w[at + k] ~= 0 and b then
            local u = (ups >> ((k - 1) * 2)) & 3
            pp[k] = math.min(b + (b * u) // 5, 255)
        end
    end
    w[at + 5] = pp[1] | (pp[2] << 8)
    w[at + 6] = pp[3] | (pp[4] << 8)
    local sum = 0
    for i = 1, 24 do sum = sum + w[i] end
    emu:write16(addr + 0x1C, sum & 0xFFFF)
    for i = 0, 11 do
        emu:write32(addr + 0x20 + i * 4, ((w[i * 2 + 1] | (w[i * 2 + 2] << 16)) ~ key) & 0xFFFFFFFF)
    end
    emu:write32(addr + 0x50, 0)
    emu:write16(addr + 0x56, emu:read16(addr + 0x58))
end

local function healParty(cfg, arg)
    if inBattle(cfg) == true then return false, "pas pendant un combat" end
    local base = {}
    for mv, pp in (arg or ""):gmatch("(%d+)=(%d+)") do base[tonumber(mv)] = tonumber(pp) end
    local saveBlock1 = resolveSaveBlock1(cfg)
    local bases = {}
    if cfg.codePrefix == "BPE" then
        if decodeAt(FIXED_PLAYER_ADDR) then table.insert(bases, FIXED_PLAYER_ADDR) end
        if saveBlock1 ~= 0 then table.insert(bases, saveBlock1 + lastGoodOffset) end
    else
        local live = findLiveParty(cfg, saveBlock1)
        if live then table.insert(bases, live) end
        if saveBlock1 ~= 0 then table.insert(bases, saveBlock1 + cfg.partyOffset) end
    end
    local first = bases[1] and decodeAt(bases[1])
    if not first then return false, "équipe non localisée" end
    local n = 0
    for bi, b in ipairs(bases) do
        local m0 = decodeAt(b)
        if m0 and (bi == 1 or m0.pid == first.pid) then
            for slot = 0, 5 do
                local a = b + slot * 100
                if not decodeAt(a) then break end
                healMon(a, base)
                if bi == 1 then n = n + 1 end
            end
        end
    end
    return true, tostring(n)
end

local expSites = nil

local function expFind()
    if expSites ~= nil then return expSites end
    expSites = false
    local rom = emu.memory.cart0
    local base, data = 0, rom:readRange(0, 0x80000)
    local a = data:find("\x19\x2C\x00\xD1\x01\x36\x01\x37\x05\x2F", 1, true)
    if not a then return false end
    local S = base + a - 1
    local function r16(o) return rom:read16(o) end
    local function literal(at, rd)
        local ins = r16(at)
        if (ins & 0xF800) ~= 0x4800 then return nil end
        return ((at + 4) & ~3) + (ins & 0xFF) * 4
    end
    local function ldr(at, rd, lit) return 0x4800 | (rd << 8) | ((lit - ((at + 4) & ~3)) >> 2) end
    local function b(at, to) return 0xE000 | (((to - at - 4) >> 1) & 0x7FF) end
    local function blTarget(at)
        local h, l = r16(at), r16(at + 2)
        if (h & 0xF800) ~= 0xF000 or (l & 0xF800) ~= 0xF800 then return nil end
        local off = ((h & 0x7FF) << 12) | ((l & 0x7FF) << 1)
        if off >= 0x400000 then off = off - 0x800000 end
        return at + 4 + off
    end
    local function blTo(at, to)
        local off = to - at - 4
        return 0xF000 | ((off >> 12) & 0x7FF), 0xF800 | ((off >> 1) & 0x7FF)
    end
    local old = r16(S + 0x112) == 0x2C19
    local site = old and S + 0x112 or S + 0x106
    local G = old and S - 0x2C or S - 0x34
    local ok = old and S + 0x13C or S + 0x12C
    local vanilla = site + 4
    local c = data:find("\x19\x2C\x05\xD1", a + 0x140, true)
    local getMon = blTarget(G + 4)
    if not c or c - a > 0x240 or not getMon then return false end
    if r16(site) ~= 0x2C19 or (r16(site + 2) & 0xFF00) ~= 0xD000 then return false end
    if r16(G) ~= 0x1C20 or r16(G + 2) ~= 0x210C then return false end
    local out = {}
    local function put(at, v) out[#out + 1] = {at, r16(at), v} end
    put(G, b(G, S + 4))
    put(S + 4, 0x2601)
    local p = G + 2
    local function emit(v) put(p, v) p = p + 2 end
    local party
    if old then
        local idx = literal(ok)
        party = literal(ok + 0xA)
        if not idx or not party then return false end
        emit(ldr(p, 1, idx))
        emit(0x1868)
        emit(0x7801)
    else
        party = literal(ok + 8)
        if not party then return false end
        emit(0x6828)
        emit(0x7C01)
    end
    emit(0x2064)
    emit(0x4348)
    emit(ldr(p, 1, party))
    emit(0x1840)
    emit(0x212D)
    local h, l = blTo(p, getMon)
    emit(h)
    emit(l)
    if old then
        emit(b(p, G + 0x24))
        p = G + 0x24
    end
    emit(0x2800)
    emit(0xD100)
    emit(b(p, ok))
    emit(b(p, vanilla))
    put(c - 1 + 2, 0x46C0)
    put(site, b(site, G + 2))
    expSites = out
    return out
end

local function expAllOn()
    local s = expFind()
    return s and emu.memory.cart0:read16(s[1][1]) == s[1][3] or false
end

local function setExpAll(on)
    local s = expFind()
    if not s then return false, "calcul d'expérience introuvable" end
    for _, p in ipairs(s) do emu.memory.cart0:write16(p[1], on and p[3] or p[2]) end
    for _, p in ipairs(s) do
        if emu.memory.cart0:read16(p[1]) ~= (on and p[3] or p[2]) then return false, "écriture impossible" end
    end
    return true, on and "1" or "0"
end

local LIVE_COUNT = {EMERALD = -3, FIRERED = -0x25B, LEAFGREEN = -0x25B, RUBY = -0x10, SAPPHIRE = -0x10}

local function liveRange(addr, len)
    if not addr or not len or len < 1 then return false end
    return (addr >= 0x02000000 and addr + len <= 0x02040000) or (addr >= 0x03000000 and addr + len <= 0x03008000)
end

local function livePeek(addr, len)
    local out = {}
    for i = 0, len - 1 do out[#out + 1] = string.format("%02x", emu:read8(addr + i)) end
    return table.concat(out)
end

local function liveSame(addr, hex)
    for i = 0, #hex / 2 - 1 do
        if emu:read8(addr + i) ~= tonumber(hex:sub(2 * i + 1, 2 * i + 2), 16) then return false end
    end
    return true
end

local function livePoke(addr, hex)
    for i = 0, #hex / 2 - 1 do emu:write8(addr + i, tonumber(hex:sub(2 * i + 1, 2 * i + 2), 16)) end
end

local function liveRequest(cfg, cheatKey)
    if cheatKey == "livelayout" then
        if inBattle(cfg) ~= false then return false, "combat" end
        local name
        for k, v in pairs(GEN3_CONFIG) do if v == cfg then name = k end end
        local sb1 = resolveSaveBlock1(cfg)
        local _, sb2 = resolveBag(cfg, sb1)
        local party = findLiveParty(cfg, sb1)
        if not party and sb1 then
            local fixed = (name == "EMERALD" and FIXED_PLAYER_ADDR) or (cfg.enemyAddr and cfg.enemyFromParty and cfg.enemyAddr - cfg.enemyFromParty)
            if fixed and decodeAt(fixed) then party = fixed end
        end
        if not sb1 or not sb2 or not party or not name then
            return false, string.format("introuvable %s %s %s", tostring(sb1), tostring(sb2), tostring(party))
        end
        local count = party + LIVE_COUNT[name]
        if emu:read8(count) ~= #readParty(party) then return false, "compte" end
        return true, string.format("%x,%x,%x,%x,%x", sb1, sb2, party, count, cfg.partyOffset)
    end
    local a, n = cheatKey:match("^peek:(%x+):(%x+)$")
    if a then
        a, n = tonumber(a, 16), tonumber(n, 16)
        if n > 0x1000 or not liveRange(a, n) then return false, "hors mémoire" end
        return true, livePeek(a, n)
    end
    local b, old, new = cheatKey:match("^swap:(%x+):(%x+):(%x+)$")
    if b then
        b = tonumber(b, 16)
        if #new % 2 ~= 0 or not liveRange(b, #new // 2) then return false, "hors mémoire" end
        if inBattle(cfg) == true then return false, "combat" end
        if #old ~= #new or not liveSame(b, old) then return false, "changé" end
        livePoke(b, new)
        return liveSame(b, new), ""
    end
    return nil
end

local RNG_ADDR = {BPE = 0x03005D80, BPR = 0x03005000, BPG = 0x03005000, AXV = 0x03004818, AXP = 0x03004818}
local rng = {addr = nil, ok = false, seed = nil, frames = 0, words = nil}

local function rngNext(v) return (v * 0x41C64E6D + 0x6073) & 0xFFFFFFFF end

local function rngReach(from, to, steps)
    for _ = 1, steps do
        from = rngNext(from)
        if from == to then return true end
    end
    return false
end

local function rngSeed(seed)
    local code = (emu:getGameCode() or ""):gsub("AGB%-", ""):sub(1, 3)
    rng.addr = rng.addr or RNG_ADDR[code]
    if not rng.addr then return false, "hasard inconnu" end
    rng.seed, rng.frames, rng.words = seed, 0, nil
    emu:write32(rng.addr, seed)
    return true, string.format("%x", rng.addr)
end

local function rngWatch()
    if not rng.seed then return end
    rng.frames = rng.frames + 1
    if rng.ok then rng.seed = nil return end
    if rng.frames < 120 then
        if rngReach(rng.seed, emu:read32(rng.addr), 2000) then rng.ok, rng.seed = true, nil end
        return
    end
    if not rng.words then
        rng.words = {}
        for a = 0x03000000, 0x03007DFC, 4 do rng.words[a] = emu:read32(a) end
        return
    end
    local found, count = nil, 0
    for a, v in pairs(rng.words) do
        local now = emu:read32(a)
        if now ~= v and rngReach(v, now, 40) then found, count = a, count + 1 end
    end
    rng.words = nil
    if count == 1 then
        rng.addr, rng.ok = found, true
        emu:write32(found, rng.seed)
        rng.seed = nil
    elseif rng.frames > 1200 then
        rng.seed = nil
    end
end
callbacks:add("frame", function() pcall(rngWatch) end)

local function runCheat(cheatKey)
    local mode, seed = cheatKey:match("^(%a+)seed:(%x+)$")
    if mode == "load" or mode == "re" then
        if mode == "load" and not emu:loadStateSlot(1) then return false, "état absent" end
        return rngSeed(tonumber(seed, 16) & 0xFFFFFFFF)
    end
    if cheatKey == "savestate1" then return emu:saveStateSlot(1), "" end
    if cheatKey == "loadstate1" then return emu:loadStateSlot(1), "" end
    local cfg = currentConfig()
    if not cfg then
        return false, "jeu non pris en charge"
    end
    local liveOk, liveDetail = liveRequest(cfg, cheatKey)
    if liveOk ~= nil then return liveOk, liveDetail end
    local expArg = cheatKey:match("^expall:([01])$")
    if expArg then return setExpAll(expArg == "1") end
    local healArg = cheatKey:match("^heal:?(.*)$")
    if healArg then return healParty(cfg, healArg) end
    local repelArg = cheatKey:match("^repel:?(%d*)$")
    if repelArg then
        local sb1 = resolveSaveBlock1(cfg)
        if type(cfg.sb1PtrAddr) == "table" then
            sb1 = 0
            for _, ptrAddr in ipairs(cfg.sb1PtrAddr) do
                local v = emu:read32(ptrAddr)
                if sb1 == 0 and v >= 0x02000000 and v < 0x0203C000 and resolveKey(cfg, v) ~= nil then sb1 = v end
            end
        end
        if sb1 == 0 or not cfg.repelVar then return false, "partie non localisée" end
        local steps = tonumber(repelArg) or 250
        emu:write16(sb1 + cfg.repelVar, steps)
        return true, tostring(steps)
    end
    local spec = GEN3_CHEATS[cheatKey]
    if not spec then return false, "triche inconnue" end
    local saveBlock1 = resolveSaveBlock1(cfg)
    local key = resolveKey(cfg, saveBlock1)
    if key == nil then
        return false, "sac non localisé (vérifie que la partie est bien chargée)"
    end
    if spec.kind == "money" then
        if not giveMoney(cfg, saveBlock1, key) then
            return false, "argent non configuré pour ce jeu"
        end
        return true, tostring(MAX_MONEY)
    end
    local keyLo = key & 0xFFFF
    local report = {}
    for _, it in ipairs(spec.list) do
        local ok, newQty = giveBagItem(cfg, saveBlock1, keyLo, it.pocket, it.item, it.qty)
        if not ok then
            return false, "sac plein"
        end
        table.insert(report, it.item .. ":" .. newQty)
    end
    return true, table.concat(report, ",")
end

local function checkCheatRequest()
    local f = io.open(CHEAT_REQUEST_PATH, "r")
    if not f then return end
    local cheatKey = f:read("*l")
    f:close()
    os.remove(CHEAT_REQUEST_PATH)
    if not cheatKey then return end
    cheatKey = cheatKey:gsub("%s+", "")

    local ok, result, detail = pcall(runCheat, cheatKey)
    local out
    if not ok then
        out = "error:" .. tostring(result)
    elseif result then
        out = "ok:" .. tostring(detail or "")
    else
        out = "error:" .. tostring(detail or "échec")
    end
    local tmp = CHEAT_RESULT_PATH .. ".tmp"
    local rf = io.open(tmp, "w")
    if rf then
        rf:write(out)
        rf:close()
        os.remove(CHEAT_RESULT_PATH)
        os.rename(tmp, CHEAT_RESULT_PATH)
    end
end

local BATTLE_MONS = {0x02024084, 0x02023BE4, 0x02024A80}
local battleMonsAddr = nil

local function stagesAt(list, mon)
    for _, base in ipairs(list) do
        for i = 0, 3 do
            local a = base + i * 0x58
            if emu:read32(a + 0x48) == mon.pid and emu:read16(a) == mon.speciesInternal and emu:read16(a + 0x2C) == mon.hpMax then
                local sg = {}
                for k = 1, 7 do
                    local v = emu:read8(a + 0x18 + k) - 6
                    if v < -6 or v > 6 then return nil end
                    sg[k] = v
                end
                battleMonsAddr = base
                return sg
            end
        end
    end
    return nil
end

local function stagesOf(mon)
    return battleMonsAddr and stagesAt({battleMonsAddr}, mon) or stagesAt(BATTLE_MONS, mon)
end

local SEND_OUT_TEXT = {
    "\000\234\213\000\028\232\230\217\000\217\226\234\227\237\027\000\228\213\230\254",
    "\000\217\231\232\000\217\226\234\227\237\027\000\228\213\230\254",
}

local SEND_OUT_EN = {
    {"\000\221\231\254\213\214\227\233\232\000\232\227\000\233\231\217\000", "\173"},
    {"\000\231\217\226\232\254\227\233\232\000", "\171"},
}

local function battleName(addr, limit)
    local bytes = {}
    for i = 0, limit - 1 do
        local v = emu:read8(addr + i)
        if v == 0xFF then break end
        bytes[#bytes + 1] = string.char(v)
    end
    return table.concat(bytes)
end

local function namesFoe(text, name, lang)
    if lang == "F" then
        for _, ending in ipairs(SEND_OUT_TEXT) do
            local prefix = name .. ending
            if text:sub(1, #prefix) == prefix then return true end
        end
    else
        for _, pair in ipairs(SEND_OUT_EN) do
            if text:find(pair[1] .. name .. pair[2], 1, true) then return true end
        end
    end
    return false
end

local function announcedFoe(textAddr, enemyAddr, enemy, lang)
    local text = battleName(textAddr, lang == "F" and 32 or 80)
    local match = nil
    for i, mon in ipairs(enemy) do
        if mon.hpCur > 0 and stagesOf(mon) then return nil end
        local name = battleName(enemyAddr + (i - 1) * 100 + 8, 10)
        if name ~= "" and namesFoe(text, name, lang) then
            if match then return nil end
            match = mon
        end
    end
    return match and match.hpCur > 0 and match or nil
end

local function writeSnapshot()
    local ok, err = pcall(function()
        local cfg = currentConfig()
        local saveBlock1 = 0
        local player, enemy = {}, {}
        local enemyAddr = nil
        if cfg then
            saveBlock1 = resolveSaveBlock1(cfg)
            enemyAddr = cfg.enemyAddr
            if cfg.codePrefix == "BPE" then

                player = findPlayerParty(saveBlock1)
            else
                local live = findLiveParty(cfg, saveBlock1)
                player = readParty(live or (saveBlock1 + cfg.partyOffset))
                if live and cfg.enemyFromParty then
                    enemyAddr = live + cfg.enemyFromParty
                end
            end

            if inBattle(cfg) ~= false then
                enemy = readParty(enemyAddr)
            end
        end

        local parts = {}
        table.insert(parts, '"game":"' .. (emu:getGameCode() or "?") .. '"')
        table.insert(parts, string.format('"frame":%d,"rng":%s', emu:currentFrame(), tostring(rng.ok)))

        if cfg then
            local posX = emu:read16(saveBlock1 + 0x00)
            local posY = emu:read16(saveBlock1 + 0x02)
            local mapGroup = emu:read8(saveBlock1 + 0x04)
            local mapNum = emu:read8(saveBlock1 + 0x05)
            if posX >= 0x8000 then posX = posX - 0x10000 end
            if posY >= 0x8000 then posY = posY - 0x10000 end
            table.insert(parts, string.format('"pos":{"x":%d,"y":%d,"mapGroup":%d,"mapNum":%d}', posX, posY, mapGroup, mapNum))
            if COOP_LOOK then
                table.insert(parts, string.format('"look":[%d,%d,%d]', COOP_LOOK[1], COOP_LOOK[2], COOP_LOOK[3]))
            end
        end

        local battling = cfg and inBattle(cfg) ~= false
        local function partyJson(party, announced)
            local items = {}
            for _, mon in ipairs(party) do
                local sg = battling and mon.pid and stagesOf(mon) or nil
                local extra = sg and string.format(',"stages":[%d,%d,%d,%d,%d,%d,%d],"active":true', sg[1], sg[2], sg[3], sg[4], sg[5], sg[6], sg[7]) or ""
                if mon == announced then extra = extra .. ',"announced":true' end
                if mon.evs then
                    extra = extra .. string.format(',"evs":{"hp":%d,"atk":%d,"def":%d,"spa":%d,"spd":%d,"spe":%d}',
                        mon.evs.hp, mon.evs.atk, mon.evs.def, mon.evs.spa, mon.evs.spd, mon.evs.spe)
                end
                table.insert(items, string.format(
                    '{"species":%d,"level":%d,"hpCur":%d,"hpMax":%d,"pid":%d,"otid":%d,"abilitySlot":%d,"status":%d,"ivs":{"hp":%d,"atk":%d,"def":%d,"spa":%d,"spd":%d,"spe":%d},"moves":[%d,%d,%d,%d],"pp":[%d,%d,%d,%d]}',
                    mon.species, mon.level, mon.hpCur, mon.hpMax, mon.pid, mon.otid, mon.abilitySlot, mon.status or 0,
                    mon.ivs.hp, mon.ivs.atk, mon.ivs.def, mon.ivs.spa, mon.ivs.spd, mon.ivs.spe,
                    mon.moves[1], mon.moves[2], mon.moves[3], mon.moves[4], mon.pp[1], mon.pp[2], mon.pp[3], mon.pp[4]
                ):sub(1, -2) .. extra .. "}")
            end
            return "[" .. table.concat(items, ",") .. "]"
        end

        local announced = nil
        if cfg and #enemy > 0 then
            local fl = emu:read32(cfg.battleFlags)
            if fl & 4 ~= 0 and fl < 0x10000000 then
                table.insert(parts, '"trainer":' .. tostring(fl & 8 ~= 0) .. ',"safari":' .. tostring(fl & 0x80 ~= 0))
                local lang = (emu:getGameCode() or ""):sub(4, 4)
                local english = lang == "E" and cfg.englishBattleText
                if fl & 9 == 8 and (lang == "F" or english) then
                    announced = announcedFoe(cfg.battleText, enemyAddr, enemy, lang)
                end
            end
        end
        table.insert(parts, '"player":' .. partyJson(player))
        table.insert(parts, '"expAll":' .. tostring(expAllOn()))
        table.insert(parts, '"enemy":' .. partyJson(enemy, announced))
        local json = "{" .. table.concat(parts, ",")
        if cfg then
            local okBag, bag = pcall(bagJson, cfg, saveBlock1)
            if okBag then json = json .. bag end
        end
        json = json .. "}"

        local f = io.open("C:/pkmn/gen3_raw.json", "w")
        if f then
            f:write(json)
            f:close()
        end
    end)
    if not ok then
        console:log("Error: " .. tostring(err))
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
    pcall(probeGMain, frameCount)
    if frameCount % 15 == 0 and realtimeBudget(PUBLISH_BUDGET) then
        writeSnapshot()
        checkCheatRequest()
    end
end)

local COOP_STEP = 16
local COOP_ORIGIN_X, COOP_ORIGIN_Y, COOP_HEAD = 112, 56, 10
local COOP_HEIGHT = 32
local COOP_FROM_VRAM = false
local COOP_SCROLL = false

local function coopLocal()
    local c = currentConfig()
    if not c or inBattle(c) == true then return nil end
    local sb = resolveSaveBlock1(c)
    if not sb or sb < 0x02000000 then return nil end
    local x, y = emu:read16(sb), emu:read16(sb + 2)
    if x >= 0x8000 then x = x - 0x10000 end
    if y >= 0x8000 then y = y - 0x10000 end
    return x, y, emu:read8(sb + 4), emu:read8(sb + 5)
end

local coopObject = {addr = nil, retry = 0}

local function coopObjectAt(a, x, y)
    if (emu:read8(a) & 1) ~= 1 or (emu:read8(a + 2) & 1) ~= 1 then return false end
    local face = emu:read8(a + 0x18) & 15
    if face < 1 or face > 4 then return false end
    return math.abs(emu:read16(a + 0x10) - (x + 7)) + math.abs(emu:read16(a + 0x12) - (y + 7)) <= 1
end

local function coopLook(x, y)
    local a = coopObject.addr
    if not a or not coopObjectAt(a, x, y) then
        coopObject.addr = nil
        if coopObject.frame and coopObject.frame < coopObject.retry then
            coopObject.frame = coopObject.frame + 1
            return 0, 0
        end
        coopObject.frame = (coopObject.frame or 0) + 1
        coopObject.retry = coopObject.frame + 60
        for b = 0x03000000, 0x03007FDC, 4 do
            if coopObjectAt(b, x, y) then coopObject.addr = b break end
        end
        if not coopObject.addr then
            for b = 0x0203FFDC, 0x02020000, -4 do
                if coopObjectAt(b, x, y) then coopObject.addr = b break end
            end
        end
        a = coopObject.addr
        if not a then return 0, 0 end
    end
    return emu:read8(a + 5) + 1, emu:read8(a + 0x18) & 15
end

local COOP_OBJ_SIZES = {[0] = {{8, 8}, {16, 16}, {32, 32}, {64, 64}}, [1] = {{16, 8}, {32, 8}, {32, 16}, {64, 32}},
                        [2] = {{8, 16}, {8, 32}, {16, 32}, {32, 64}}}

local function coopMaskKey(mask, w, h)
    local rows = {}
    for yy = 0, h - 1 do
        local bits = 0
        for xx = 0, w - 1 do
            if mask[yy * 32 + xx] then bits = bits | (1 << xx) end
        end
        rows[#rows + 1] = bits
    end
    return table.concat(rows, ",")
end

local coopOamCache = {frame = nil, list = {}, prio = 2}

local function coopOamSprites(oam, disp)
    local frame = emu:currentFrame()
    local c = coopOamCache
    if c.frame == frame and c.disp == disp then return c.list, c.prio end
    local list, prio = {}, 2
    if (disp & 0x1000) ~= 0 then
        for i = 0, 127 do
            local a0, a1, a2 = oam:read16(8 * i), oam:read16(8 * i + 2), oam:read16(8 * i + 4)
            local mode = (a0 >> 10) & 3
            if (a0 & 0x300) == 0 and mode == 0 then
                local size = COOP_OBJ_SIZES[a0 >> 14] and COOP_OBJ_SIZES[a0 >> 14][(a1 >> 14) + 1]
                if size then
                    local y, x = a0 & 0xFF, a1 & 0x1FF
                    if y >= 160 then y = y - 256 end
                    if x >= 256 then x = x - 512 end
                    if x == COOP_ORIGIN_X and y == COOP_ORIGIN_Y then prio = (a2 >> 10) & 3 end
                    list[#list + 1] = {x, y, size[1], size[2], a0, a1, a2}
                end
            end
        end
    end
    c.frame, c.disp, c.list, c.prio = frame, disp, list, prio
    return list, prio
end

local function coopMask(sx, sy, w, h)
    local io, vram, oam = emu.memory.io, emu.memory.vram, emu.memory.oam
    if not io or not vram or not oam then return nil, "" end
    local disp = io:read16(0)
    local all, objPrio = coopOamSprites(oam, disp)
    local sprites = {}
    for _, s in ipairs(all) do
        local x, y = s[1], s[2]
        if x < sx + w and x + s[3] > sx and y < sy + h and y + s[4] > sy and y + s[4] > sy + h then
            sprites[#sprites + 1] = s
        end
    end
    local mask = {}
    local any = false
    for n = 0, 3 do
        if (disp & (0x100 << n)) ~= 0 then
            local cnt = io:read16(8 + 2 * n)
            if (cnt & 3) < objPrio then
                local hofs, vofs = io:read16(0x10 + 4 * n) & 0x1FF, io:read16(0x12 + 4 * n) & 0x1FF
                local charBase, screenBase = ((cnt >> 2) & 3) * 0x4000, ((cnt >> 8) & 31) * 0x800
                local wide, tall = (cnt >> 14) & 1, (cnt >> 15) & 1
                local deep = (cnt & 0x80) ~= 0
                local W, H = wide == 1 and 512 or 256, tall == 1 and 512 or 256
                local y0 = sy
                while y0 < sy + h do
                    local by = (y0 + vofs) % H
                    local rowEnd = math.min(sy + h, y0 + 8 - by % 8)
                    local x0 = sx
                    while x0 < sx + w do
                        local bx = (x0 + hofs) % W
                        local colEnd = math.min(sx + w, x0 + 8 - bx % 8)
                        local block = (bx >= 256 and 1 or 0) + (by >= 256 and (wide == 1 and 2 or 1) or 0)
                        local entry = vram:read16(screenBase + block * 0x800 + (((by % 256) // 8) * 32 + (bx % 256) // 8) * 2)
                        local tile, hf, vf = entry & 0x3FF, (entry >> 10) & 1, (entry >> 11) & 1
                        for yy = y0, rowEnd - 1 do
                            if yy >= 0 and yy < 160 then
                                local r = ((yy + vofs) % H) % 8
                                if vf == 1 then r = 7 - r end
                                for xx = x0, colEnd - 1 do
                                    if xx >= 0 and xx < 240 then
                                        local c = ((xx + hofs) % W) % 8
                                        if hf == 1 then c = 7 - c end
                                        local index
                                        if deep then
                                            index = vram:read8(charBase + tile * 64 + r * 8 + c)
                                        else
                                            index = (vram:read8(charBase + tile * 32 + r * 4 + (c >> 1)) >> ((c & 1) * 4)) & 15
                                        end
                                        if index ~= 0 then
                                            mask[(yy - sy) * 32 + (xx - sx)] = true
                                            any = true
                                        end
                                    end
                                end
                            end
                        end
                        x0 = colEnd
                    end
                    y0 = rowEnd
                end
            end
        end
    end
    for _, sp in ipairs(sprites) do
        local x, y, sw, shh, a0, a1, a2 = sp[1], sp[2], sp[3], sp[4], sp[5], sp[6], sp[7]
        if ((a2 >> 10) & 3) <= objPrio then
            local deep = (a0 & 0x2000) ~= 0
            local hf, vf = (a1 >> 12) & 1, (a1 >> 13) & 1
            local tile = a2 & 0x3FF
            local across = sw // 8
            for yy = math.max(y, sy), math.min(y + shh, sy + h) - 1 do
                local ry = yy - y
                if vf == 1 then ry = shh - 1 - ry end
                for xx = math.max(x, sx), math.min(x + sw, sx + w) - 1 do
                    local rx = xx - x
                    if hf == 1 then rx = sw - 1 - rx end
                    local t = (ry // 8) * across + rx // 8
                    local index
                    if deep then
                        index = vram:read8(0x10000 + (tile + 2 * t) * 32 + (ry % 8) * 8 + rx % 8)
                    else
                        index = (vram:read8(0x10000 + (tile + t) * 32 + (ry % 8) * 4 + ((rx % 8) >> 1)) >> (((rx % 8) & 1) * 4)) & 15
                    end
                    if index ~= 0 then
                        mask[(yy - sy) * 32 + (xx - sx)] = true
                        any = true
                    end
                end
            end
        end
    end
    if not any then return nil, "" end
    return mask, coopMaskKey(mask, w, h)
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
    if coop.stamp == nil then
        COOP_LOOK = nil
        if coop.me then
            coop.me = nil
            coopHideAll()
        end
        return
    end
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

local COOP_TALK_LOCK = {EMERALD = 0x03000F2C, FIRERED = 0x03000F9C, LEAFGREEN = 0x03000F9C, RUBY = 0x030006A4, SAPPHIRE = 0x030006A4}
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
    local talkCfg = currentConfig()
    local talkName
    for k, v in pairs(GEN3_CONFIG) do if v == talkCfg then talkName = k end end
    local lockAddr = talkName and COOP_TALK_LOCK[talkName]
    if not lockAddr or emu:read8(lockAddr) ~= 0 or inBattle(talkCfg) then return 0 end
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

console:log("Gen3 bridge loaded. Writing C:/pkmn/gen3_raw.json ~4x/sec.")
writeSnapshot()
