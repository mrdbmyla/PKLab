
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

    local level = emu:read8(addr + 0x54)
    if level < 1 or level > 100 then return nil end
    local hpCur = emu:read16(addr + 0x56)
    local hpMax = emu:read16(addr + 0x58)
    if hpMax < 1 or hpMax > 2000 then return nil end

    return {
        species = species, speciesInternal = speciesInternal, level = level, hpCur = hpCur, hpMax = hpMax,
        pid = pid, otid = otid, abilitySlot = abilitySlot, ivs = ivs, moves = moves, pp = pp,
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

local function runCheat(cheatKey)
    if cheatKey == "savestate1" then return emu:saveStateSlot(1), "" end
    if cheatKey == "loadstate1" then return emu:loadStateSlot(1), "" end
    local cfg = currentConfig()
    if not cfg then
        return false, "jeu non pris en charge"
    end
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
    local rf = io.open(CHEAT_RESULT_PATH, "w")
    if rf then
        rf:write(out)
        rf:close()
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

        if cfg then
            local posX = emu:read16(saveBlock1 + 0x00)
            local posY = emu:read16(saveBlock1 + 0x02)
            local mapGroup = emu:read8(saveBlock1 + 0x04)
            local mapNum = emu:read8(saveBlock1 + 0x05)
            if posX >= 0x8000 then posX = posX - 0x10000 end
            if posY >= 0x8000 then posY = posY - 0x10000 end
            table.insert(parts, string.format('"pos":{"x":%d,"y":%d,"mapGroup":%d,"mapNum":%d}', posX, posY, mapGroup, mapNum))
        end

        local battling = cfg and inBattle(cfg) ~= false
        local function partyJson(party, announced)
            local items = {}
            for _, mon in ipairs(party) do
                local sg = battling and mon.pid and stagesOf(mon) or nil
                local extra = sg and string.format(',"stages":[%d,%d,%d,%d,%d,%d,%d],"active":true', sg[1], sg[2], sg[3], sg[4], sg[5], sg[6], sg[7]) or ""
                if mon == announced then extra = extra .. ',"announced":true' end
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
    pcall(probeGMain, frameCount)
    if frameCount % 15 == 0 then
        local now = os.clock()
        if now - lastWrite >= 0.2 then
            lastWrite = now
            writeSnapshot()
            checkCheatRequest()
        end
    end
end)

console:log("Gen3 bridge loaded. Writing C:/pkmn/gen3_raw.json ~4x/sec.")
writeSnapshot()
