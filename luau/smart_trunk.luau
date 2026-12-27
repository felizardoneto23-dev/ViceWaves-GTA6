-- Smart Trunk 1.1.0 for VISE (Luau, GTA VI 1.0.2.1)
--
-- Behind your car, trunk open or closed, A (Cross) packs the loot in that trunk into as few bags as possible. The prompt
-- is dark while there is nothing to tidy. Bags you carry are left alone.
-- The automatic does the same for all your trunks when you turn it on and when the game starts, and for a trunk you put
-- a bag into.
--   Hold RB (R1) and tap D-pad down twice : turns the automatic on and off.
--
-- Install: copy this file to VISE's "scripts" folder. Made by build.py, change the files in scripts/ instead.
--
-- Idea: Jonas. Inventory code adapted from Merge Da Bags 1.0.4 by NaveeleaL (MIT), which credits Maxello1's Stash Bag addon and Kerosene's
-- inventory.cpp (github.com/ACDevkit/Kerosene, MIT) for the layout of the inventory. See LICENSE.

if type((vise :: any).memory) ~= "table" or type((vise :: any).gameui) ~= "table" or type(((vise :: any).gameui).prompt_pressed) ~= "function" then
    vise.log("Smart Trunk: requer VISE 1.0.0+ (ignorado)")
    return
end

local MenuBridge = require("menu_bridge")
local Core = (function() -- scripts/lib/smart_trunk_core.luau
-- Smart Trunk: logic only. Nothing in here calls the game or the mod loader, so it can be tested outside the game
-- and reused with another loader.
--
-- A bag is { id, place, trunk, stacks = { { item, quantity, ... } }, partial }
--   place : id of what the bag lies in (one trunk or one character). Only bags in the same place are merged.
--   trunk : true for a bag in a car
--   partial : true when not everything in the bag could be read, so its fill is not known

local Core = {}

local EPS = 0.000001
local MAX_PERMUTED = 4 -- up to this many bags, every order is tried

-- Share of a bag that one unit takes. The game does not refuse too much loot, so this has to be counted here.
-- Measured by NaveeleaL (Merge Da Bags). Loot that is not listed is never moved.
Core.SIZE = {
    [0x8F9D8CFA] = 0.08, -- Pills
    [0xBEFB879F] = 0.08, -- Weed
    [0x961EDE90] = 0.019, -- Jewelry
    [0xF0C21B48] = 0.019, -- Precious Jewelry
    [0x8F07F1C7] = 0.019, -- Imitation Jewelry
    [0xC7E59BAC] = 0.03, -- Jewelry #2
    [0xE60D02F5] = 0.125, -- Cocaine
    [0xC4068DE5] = 0.0625, -- Half Brick Cocaine
    [0x446B2FFD] = 0.08, -- Crystal
    [0xED5FEE9F] = 0.08, -- Ecstasy
    [0x0E75D177] = 0.05, -- Marked Bills
    [0x20B875FC] = 0.1, -- Marked Bills #2
    [0x38AA25DF] = 0.05, -- Marked Bills #3
    [0x4D394EFD] = 0.05, -- Marked Bills #4
    [0xFAEF2A6A] = 0.05, -- Marked Bills #5
    [0x2344AD8C] = 0.05, -- Purple Dank
    -- Not measured. The biggest size seen so far, so that a bag gets too empty rather than too full:
    [0xD298FD10] = 0.125, -- Skimmed Brick of Cocaine
    [0xF7E34C21] = 0.125, -- Molly
    [0x849EFA14] = 0.125, -- Shrooms
    [0x1447376B] = 0.125, -- Acid
    [0xB86E6A13] = 0.125, -- Anabolics
}

Core.NAMES = {
    [0x961EDE90] = "Jewelry", [0xC7E59BAC] = "Jewelry #2", [0xF0C21B48] = "Precious Jewelry",
    [0xB705AF17] = "Gems", [0xB6FB86ED] = "Gold", [0x8F07F1C7] = "Imitation Jewelry",
    [0x0E75D177] = "Marked Bills", [0x20B875FC] = "Marked Bills #2", [0x38AA25DF] = "Marked Bills #3",
    [0x4D394EFD] = "Marked Bills #4", [0xFAEF2A6A] = "Marked Bills #5", [0x661B9048] = "Cash Stacks",
    [0xE60D02F5] = "Cocaine", [0xC4068DE5] = "Half Brick Cocaine", [0xD298FD10] = "Skimmed Brick of Cocaine",
    [0xBEFB879F] = "Weed", [0x8F9D8CFA] = "Pills", [0xED5FEE9F] = "Ecstasy", [0xF7E34C21] = "Molly",
    [0x446B2FFD] = "Crystal", [0x2344AD8C] = "Purple Dank", [0x849EFA14] = "Shrooms", [0x1447376B] = "Acid",
    [0xB86E6A13] = "Anabolics",
}

-- Kinds of loot that are kept apart if that costs no bag. Everything not listed here counts as narcotics.
local KIND = { [0xB705AF17] = "jewelry", [0xB6FB86ED] = "jewelry", [0x661B9048] = "money" }
for item, name in pairs(Core.NAMES) do
    if string.find(name, "Jewelry", 1, true) then
        KIND[item] = "jewelry"
    elseif string.find(name, "Marked Bills", 1, true) then
        KIND[item] = "money"
    end
end

function Core.kind(item)
    return KIND[item] or (Core.NAMES[item] and "narcotics" or "other")
end

function Core.name(item)
    return Core.NAMES[item] or string.format("%08X", item)
end

-- 0 to 1 (more if the game overfilled it), or nil when it is not known
function Core.fill(bag)
    if bag.partial then
        return nil
    end
    local sum = 0
    for _, loot in ipairs(bag.stacks) do
        local size = Core.SIZE[loot.item]
        if not size then
            return nil
        end
        sum += size * loot.quantity
    end
    return sum
end

-- item -> units, over all bags
function Core.totals(bags)
    local sum = {}
    for _, bag in ipairs(bags) do
        for _, loot in ipairs(bag.stacks) do
            sum[loot.item] = (sum[loot.item] or 0) + loot.quantity
        end
    end
    return sum
end

function Core.same_totals(a, b)
    for item, n in pairs(a) do
        if b[item] ~= n then
            return false
        end
    end
    for item in pairs(b) do
        if a[item] == nil then
            return false
        end
    end
    return true
end

function Core.groups(bags)
    local list, by_place = {}, {}
    for _, bag in ipairs(bags) do
        if not by_place[bag.place] then
            by_place[bag.place] = {}
            table.insert(list, by_place[bag.place])
        end
        table.insert(by_place[bag.place], bag)
    end
    return list
end

-- How different kinds of loot may be put together: never, only if that empties a bag, or always
local MIXING = { "never", "to_empty", "always" }

local function kinds_in(b)
    local n = 0
    for _, units in pairs(b.kinds) do
        n += units > 0 and 1 or 0
    end
    return n
end

local function new_state(order, big_first)
    local state = {}
    for i, bag in ipairs(order) do
        local left, index, kinds, units = {}, {}, {}, 0
        for s, loot in ipairs(bag.stacks) do
            left[s] = loot.quantity
            index[s] = s
            units += loot.quantity
            local kind = Core.kind(loot.item)
            kinds[kind] = (kinds[kind] or 0) + loot.quantity
        end
        if big_first then
            table.sort(index, function(x, y)
                local sx, sy = Core.SIZE[bag.stacks[x].item] or 0, Core.SIZE[bag.stacks[y].item] or 0
                if sx ~= sy then
                    return sx > sy
                end
                return x < y
            end)
        end
        state[i] = { bag = bag, left = left, index = index, kinds = kinds, units = units, fill = Core.fill(bag) }
    end
    return state
end

local function result_of(state, moves)
    local freed, mixed, packed = 0, 0, 0
    for _, b in ipairs(state) do
        if b.units == 0 and not b.bag.partial then
            freed += 1
        end
        mixed += math.max(kinds_in(b) - 1, 0)
        packed += (b.fill or 0) ^ 2
    end
    return { moves = moves, freed = freed, mixed = mixed, packed = packed }
end

local function pour(target, source, moves, same_kind)
    for _, s in ipairs(source.index) do
        local loot = source.bag.stacks[s]
        local size, kind = Core.SIZE[loot.item], Core.kind(loot.item)
        if size and source.left[s] > 0 and (not same_kind or (target.kinds[kind] or 0) > 0) then
            local n = math.min(source.left[s], math.floor((1 - target.fill) / size + EPS))
            if n > 0 then
                table.insert(moves, { loot = loot, n = n, from = source.bag, to = target.bag })
                source.left[s] -= n
                source.units -= n
                source.kinds[kind] -= n
                target.units += n
                target.kinds[kind] = (target.kinds[kind] or 0) + n
                target.fill += n * size
                if source.fill then
                    source.fill -= n * size
                end
            end
        end
    end
end

-- Fills the bags in the given order, each one from the bags after it. A bag that was filled is never emptied again, so
-- the moves can be carried out one by one without a bag ever getting too full.
local function simulate(order, sources_backwards, big_first, mixing)
    local state, moves = new_state(order, big_first), {}
    for to = 1, #state - 1 do
        local target = state[to]
        if target.fill and target.units > 0 then -- the game removes empty bags, so they are no target
            local first, last, dir = to + 1, #state, 1
            if sources_backwards then
                first, last, dir = #state, to + 1, -1
            end
            for from = first, last, dir do
                pour(target, state[from], moves, true)
            end
            if mixing ~= "never" then
                for from = first, last, dir do
                    local source = state[from]
                    if mixing == "always" or (source.fill and target.fill + source.fill <= 1 + EPS) then
                        pour(target, source, moves, false)
                    end
                end
            end
        end
    end
    return result_of(state, moves)
end

local function permutations(list)
    local out = {}
    local function go(n)
        if n <= 1 then
            table.insert(out, table.clone(list))
            return
        end
        for i = 1, n do
            list[i], list[n] = list[n], list[i]
            go(n - 1)
            list[i], list[n] = list[n], list[i]
        end
    end
    go(#list)
    return out
end

local function better(a, b)
    if a.freed ~= b.freed then
        return a.freed > b.freed
    end
    if a.mixed ~= b.mixed then
        return a.mixed < b.mixed
    end
    if math.abs(a.packed - b.packed) > EPS then
        return a.packed > b.packed -- few full bags rather than many half full ones
    end
    return #a.moves < #b.moves
end

local function plan_group(group, apart)
    local sorted = table.clone(group)
    local position = {}
    for i, bag in ipairs(group) do
        position[bag] = i
    end
    table.sort(sorted, function(x, y)
        local fx, fy = Core.fill(x) or -1, Core.fill(y) or -1
        if fx ~= fy then
            return fx > fy
        end
        return position[x] < position[y]
    end)
    local orders = { sorted }
    if #sorted <= MAX_PERMUTED then
        orders = permutations(table.clone(sorted))
    else
        for i = 2, #sorted do -- each bag once as the first one to be filled
            local order = table.clone(sorted)
            table.insert(order, 1, table.remove(order, i))
            table.insert(orders, order)
        end
    end
    local as_is = result_of(new_state(group, false), {})
    local best = as_is
    for _, order in ipairs(orders) do
        for _, backwards in ipairs({ true, false }) do
            for _, big_first in ipairs({ false, true }) do
                for _, mixing in ipairs(apart and { "never" } or MIXING) do
                    local result = simulate(order, backwards, big_first, mixing)
                    if better(result, best) then
                        best = result
                    end
                end
            end
        end
    end
    return best.freed > as_is.freed and best or as_is -- loot is only moved if that frees a bag
end

-- Moves for all places, or only for those in `places` (a set). With `apart`, no kind is put to another one. First as few bags as
-- possible, then as little mixing of kinds as possible, then full bags. No moves if no bag is freed.
-- Returns { moves, freed, unknown = name of loot that was left alone or nil, pairs = two bags in one place }
function Core.plan(bags, places, apart)
    local out = { moves = {}, freed = 0, unknown = nil, pairs = false }
    for _, group in ipairs(Core.groups(bags)) do
        if #group > 1 and (not places or places[group[1].place]) then
            out.pairs = true
            for _, bag in ipairs(group) do
                for _, loot in ipairs(bag.stacks) do
                    if not Core.SIZE[loot.item] then
                        out.unknown = Core.name(loot.item)
                    end
                end
            end
            local result = plan_group(group, apart)
            table.move(result.moves, 1, #result.moves, #out.moves + 1, out.moves)
            out.freed += result.freed
        end
    end
    return out
end

-- ---------------------------------------------------------------------------------------------------------------------
-- Watcher: notices a trunk it has not seen yet, and that a bag was put into one.
-- ---------------------------------------------------------------------------------------------------------------------

local Watcher = {}
Watcher.__index = Watcher

function Core.new_watcher()
    return setmetatable({ known = {}, pending = {} }, Watcher)
end

local function trunks(bags)
    local out = {}
    for _, bag in ipairs(bags) do
        if bag.trunk then
            local t = out[bag.place] or { ids = {}, count = 0, parts = {} }
            out[bag.place] = t
            t.ids[bag.id] = true
            t.count += 1
            for _, loot in ipairs(bag.stacks) do
                table.insert(t.parts, string.format("%s:%08X:%.0f", bag.id, loot.item, loot.quantity))
            end
        end
    end
    for _, t in pairs(out) do
        table.sort(t.parts)
        t.signature = table.concat(t.parts, "|")
    end
    return out
end

-- Forget everything: another save or another character. All trunks count as not seen yet.
function Watcher:reset()
    self.known, self.pending = {}, {}
end

-- Take the current state as given, without reacting to it.
function Watcher:accept(bags)
    self.pending = {}
    self:_remember(trunks(bags))
end

function Watcher:_remember(now)
    for place in pairs(self.known) do
        self.known[place] = {} -- an emptied trunk stays known, so the next bags in it count as new
    end
    for place, t in pairs(now) do
        self.known[place] = t.ids
    end
end

-- Returns a set of trunks to tidy up, or nil. A trunk is reported once it looked the same twice in a row, so that
-- nothing moves while bags are still being put in or a save is still loading.
function Watcher:observe(bags)
    local now = trunks(bags)
    local ready = nil
    for place, signature in pairs(self.pending) do
        local t = now[place]
        if not t or t.count < 2 then
            self.pending[place] = nil
        elseif t.signature == signature then
            self.pending[place] = nil
            ready = ready or {}
            ready[place] = true
        else
            self.pending[place] = t.signature
        end
    end
    for place, t in pairs(now) do
        local before = self.known[place] or {}
        if t.count > 1 and not (ready and ready[place]) then
            for id in pairs(t.ids) do
                if not before[id] then
                    self.pending[place] = t.signature
                    break
                end
            end
        end
    end
    self:_remember(now)
    return ready
end

return Core
end)()

-- Hold the first button and tap the second one twice to turn the automatic on and off. A short tap down only shows the
-- objective and the map. Taken by the game: LB (weapon wheel), RB + right (other character), holding a direction.
-- Taken by VISE's menu: RB + left, RB + A, LB + left, LB + right.
local PAD_HOLD_BUTTON = "RB"
local PAD_TAP_BUTTON = "DPAD_DOWN"
local PAD_TAP_TIME = 0.5 -- seconds at most from one tap to the next
local WATCH_EVERY = 2 -- seconds between two looks into the trunks
local FIRST_LOOK_AFTER = 0.3 -- the prompt has to wait for the first look
local FIND_CARS_EVERY = 30 -- seconds until the cars are searched again, if none were found
local MENU_POLL_S = 0.1
local TRUNK_CHECK_EVERY = 0.2 -- seconds between two looks at where the player stands
local BEHIND_FOR = 0.5 -- seconds behind the car before the prompt appears, not when just passing by
-- The game's own movement of bending into a trunk and moving things about, two seconds long, repeated while loot is moved
local LID_OPEN = 0.3 -- of 1; with a big spoiler the lid does not open all the way
local GESTURE_DICT = "gameplay@interaction_prop@veh_storage@car_sedan@outfit_swap@default@stand@2h@mid"
local GESTURE_CLIP = 0x4297EC12
local GESTURE_LENGTH = 1.9
local GESTURE_MAX = 12 -- seconds, whatever happens
local NO_ENTITY = string.rep("\0", 16)
local LINES_PER_TICK = 8 -- VISE drops lines when a script logs more than 16 per tick
local WAIT_AFTER_MOVE = 0.4 -- the game works a transfer off in a queue
local WAIT_BEFORE_CHECK = 1.5
local READS_PER_TICK = 150
local READS_PER_TICK_WATCH = 40
local MAX_RECORDS = 40000
local MAX_DEPTH = 10
local MAX_STACKS = 64

local SLOTS_CHARACTER = { 0xD07C7F8D, 0xDEA71BFA } -- Jason, Lucia
local ITEM_CHARACTER = 0x4F31C2D3
local ITEM_WARDROBE = 0x350BCC77 -- thousands of clothes, never searched
local ITEM_CARRIED = 0xADD53A2D
local ITEM_CARS = 0x87C367A9
local SLOT_LOOT = 0xE2F17C38
local SLOT_TRUNK = 0x23C538BE

local TEXTS = {
    ["en"] = {
        desc = "Packs the loot in your trunk into as few bags as possible.",
        auto = "Tidy trunk automatically",
        auto_desc = "When you turn this on, when the game starts, and whenever you put a bag into a trunk that already holds one.",
        nothing = "Show \"Nothing to tidy\"",
        nothing_desc = "Off: the prompt at the trunk is only there when something can be tidied.",
        mix = "Mix kinds of loot to free a bag",
        mix_desc = "Off: money, narcotics and jewelry are never put together, even if that takes more bags.",
        movement = "Movement",
        movement_desc = "Your character goes through the bags when you tidy an open trunk. Off: only the loot moves.",
        shortcut = "Controller shortcut",
        shortcut_desc = "Hold RB and tap D-pad down twice to turn the automatic on or off.",
        prompt = "Tidy bags",
        prompt_nothing = "Nothing to tidy",
        moving = "Moving loot...",
        merged = "Loot packed - bags freed: %d",
        partial = "Loot packed - bags freed: %d. Left alone (size unknown): %s",
        stopped = "Stopped early, no loot lost",
        changed = "Loot amount changed! Check your bags before saving.",
        failed = "Bags could not be read",
        auto_on = "Automatic trunk tidying: ON",
        auto_off = "Automatic trunk tidying: OFF",
        fault = "Error, mod disabled. Details in vise.log",
    },
    ["pt"] = {
        desc = "Junta o saque do porta-malas no menor número de bolsas possível.",
        auto = "Organizar porta-malas automaticamente",
        auto_desc = "Ao ligar, ao iniciar o jogo e sempre que você guardar uma bolsa num porta-malas que já tem outra.",
        nothing = "Mostrar \"Nada a organizar\"",
        nothing_desc = "Desligado: o aviso no porta-malas só aparece quando há algo para organizar.",
        mix = "Misturar tipos para liberar bolsa",
        mix_desc = "Desligado: notas, narcóticos e joias nunca são juntados, mesmo que ocupem mais bolsas.",
        movement = "Animação",
        movement_desc = "O personagem mexe nas bolsas ao organizar com o porta-malas aberto. Desligado: só o saque é movido.",
        shortcut = "Atalho do controle",
        shortcut_desc = "Segure RB e toque duas vezes na seta para baixo para ligar ou desligar o automático.",
        prompt = "Organizar bolsas",
        prompt_nothing = "Nada a organizar",
        moving = "Movendo o saque...",
        merged = "Saque organizado - bolsas liberadas: %d",
        partial = "Saque organizado - bolsas liberadas: %d. Não movido (tamanho desconhecido): %s",
        stopped = "Interrompido antes do fim, nenhum saque perdido",
        changed = "A quantidade de saque mudou! Confira as bolsas antes de salvar.",
        failed = "Não foi possível ler as bolsas",
        auto_on = "Porta-malas automático: LIGADO",
        auto_off = "Porta-malas automático: DESLIGADO",
        fault = "Erro, mod desativado. Detalhes em vise.log",
    },
}

local T = TEXTS["en"]
local auto = false -- until the player turns it on
local options = { nothing = true, mix = true, movement = true, shortcut = true } -- as in the menu
local fault = false -- something is wrong with the game's inventory: the mod stays off until it is reloaded
local job = nil -- a search through the inventory that is running
local plan = nil -- moves still to be sent, then the check
local cars = nil -- where the cars are in the inventory, so that a look into the trunks does not search everything
local last_inv = nil
local watcher = Core.new_watcher()
local watch_timer = 0
local tidy_trunks = false -- the automatic was just turned on: all trunks are due once
local poll_timer = 0
local pad_was_down = false
local pad_tap_left = 0 -- time left for the second tap
local listing = {} -- lines about the bags still to be written
local snapshot = nil -- the bags as last seen
local car = nil -- the car the player stands behind, or else the one last there
local car_id = nil -- its number in the inventory, from the cards
local last_car = nil -- the car the player is in or last sat in
local cards = nil -- the current cars of both characters as the game knows them, false if they cannot be read
local used = {} -- cars used since the mod was loaded, the newest first
local learned = {} -- model of a car -> its trunk in the inventory, false if there are two cars of that model
local car_trunk = {} -- the same for the very cars used since the mod was loaded
local trunks = {} -- all trunks of the player's cars that are out, also empty ones -> the car they are in
local visit = 0 -- counts up whenever the player walks up to a car
local snapshot_visit = nil
local prompt_off = false -- something about the prompt failed: only the prompt stays off
local prompt_id = nil
local prompt_place = nil
local prompt_text = nil
local prompt_bright = nil -- can it be used right now? Dark if not, like the prompts of the game
local prompt_timer = 0
local prompt_tries = 0
local behind_for = 0
local at_trunk = false
local gesture = nil -- the player's character is going through the trunk
local gesture_off = false -- the movement failed: loot is still tidied, only without it
local message = nil
local message_left = 0
local bridge = MenuBridge.new()
local page = nil

local function log(text)
    vise.log("smart_trunk: " .. text)
end

-- A notice of the game itself. The game cuts it after two short lines, so a longer text gets several.
local function notice(text)
    local parts = { "" }
    for word in string.gmatch(text, "%S+") do
        local last = parts[#parts]
        local letters = string.gsub(last .. word, "[\128-\191]", "") -- counts letters, not bytes
        if last ~= "" and #letters > 50 then
            table.insert(parts, word)
        else
            parts[#parts] = last == "" and word or last .. " " .. word
        end
    end
    for _, part in ipairs(parts) do
        local shown = false
        for _, kind in ipairs({ "card", "toast", "tip" }) do
            local ok, id = pcall(vise.gameui.notice, kind, "Smart Trunk", part, nil, 6)
            if ok and id then
                shown = true
                break
            end
        end
        if not shown then
            return false
        end
    end
    return true
end

local function say(text)
    message = nil
    log(text)
    local ok, shown = pcall(notice, text)
    if not (ok and shown) then
        message = text
        message_left = 8
    end
end

local function busy(text)
    message = text
    message_left = 60
end

local function disable(reason)
    if fault then
        return
    end
    fault = true
    job = nil
    plan = nil
    log("disabled: " .. reason)
    say(T.fault)
end

-- After the first failure nothing is called any more: a crashed native can leave locks behind in the game.
local function N(name, sig, ...)
    if fault then
        return nil
    end
    local ok, result = pcall(vise.native.call, name, sig, ...)
    if not ok then
        disable(name .. " failed: " .. string.sub(tostring(result), 1, 150))
        return nil
    end
    return result
end

-- ---------------------------------------------------------------------------------------------------------------------
-- Inventory records
-- ---------------------------------------------------------------------------------------------------------------------

local function guid_text(b, at)
    return string.format("%08X-%08X-%08X-%08X", buffer.readu32(b, at), buffer.readu32(b, at + 4),
        buffer.readu32(b, at + 8), buffer.readu32(b, at + 12))
end

local function guid_copy(b, at)
    local g = buffer.create(32)
    buffer.copy(g, 0, b, at, 16)
    return g
end

local function guid_empty(b, at)
    return buffer.readu32(b, at) == 0 and buffer.readu32(b, at + 4) == 0
        and buffer.readu32(b, at + 8) == 0 and buffer.readu32(b, at + 12) == 0
end

-- Record: 0x00 GUID, 0x10 item, 0x14 parent GUID, 0x24 slot, 0x30 quantity (64 bit), 0x38 children
local function parse(b)
    return {
        guid = guid_copy(b, 0),
        id = guid_text(b, 0),
        item = buffer.readu32(b, 0x10),
        parent = guid_copy(b, 0x14),
        parent_id = guid_text(b, 0x14),
        has_parent = not guid_empty(b, 0x14),
        slot = buffer.readu32(b, 0x24),
        quantity = buffer.readu32(b, 0x30) + buffer.readu32(b, 0x34) * 4294967296,
        kids = math.min(buffer.readu32(b, 0x38), 8192),
    }
end

local function read_record(inv, guid)
    local out = buffer.create(256)
    if N("INVENTORY::INVENTORY_GET_INVENTORY_ITEM", "i32,buf,buf,b->b", inv, guid, out, false) == true then
        return parse(out)
    end
    return nil
end

local function read_child(inv, guid, index)
    local out = buffer.create(256)
    if N("INVENTORY::_INVENTORY_GET_INVENTORY_ITEM_CHILD", "i32,buf,i32,buf->b", inv, guid, index, out) == true
        and not guid_empty(out, 0) then
        return parse(out)
    end
    return nil
end

local function find_guid(inv, parent, item, slot)
    local out = buffer.create(32)
    if N("INVENTORY::INVENTORY_GET_GUID_FROM_ITEMID", "i32,buf,u32,u32,buf->b", inv, parent, item, slot, out) == true
        and not guid_empty(out, 0) then
        return out
    end
    return nil
end

local function read_bag(inv, r, trunk, holder)
    local stacks = {}
    for i = 0, math.min(r.kids, MAX_STACKS) - 1 do
        local loot = read_child(inv, r.guid, i)
        if fault then
            return nil
        end
        if loot and loot.slot == SLOT_LOOT then
            -- VISE does not tell scripts the version of the game. Loot that does not name its own bag as parent means
            -- that a patch changed the records, and then nothing in them can be trusted.
            if loot.parent_id ~= r.id then
                disable("the inventory looks different from GTA VI 1.0.2.1, was the game updated?")
                return nil
            end
            table.insert(stacks, loot)
        end
    end
    return { r = r, id = r.id, place = r.parent_id, trunk = trunk, holder = holder, stacks = stacks, partial = r.kids > MAX_STACKS }
end

-- ---------------------------------------------------------------------------------------------------------------------
-- Search. Modes: "watch" (a look into the trunks), "auto", "check"
-- ---------------------------------------------------------------------------------------------------------------------

local function current_inventory()
    local ped = N("PLAYER::PLAYER_PED_ID", "->h")
    if fault or not vise.native.handle_valid(ped) then
        return nil
    end
    local inv = N("INVENTORY::_INVENTORY_GET_INVENTORY_ID_FROM_PED", "h->i32", ped)
    if inv == nil or inv == -1 or inv == 0 then
        return nil
    end
    return inv
end

local function find_root(inv)
    local root = nil
    for _, slot in ipairs(SLOTS_CHARACTER) do
        local who = find_guid(inv, buffer.create(32), ITEM_CHARACTER, slot)
        root = root or (who and read_record(inv, who))
    end
    for _ = 1, 16 do
        if not root or not root.has_parent then
            break
        end
        root = read_record(inv, root.parent)
    end
    return root
end

-- Starts at the cars found earlier, or nil if they are not there any more
local function cars_stack(inv)
    if not cars or #cars == 0 then
        return nil
    end
    local stack = {}
    for _, car in ipairs(cars) do
        local r = read_record(inv, car.guid)
        if not r or r.item ~= ITEM_CARS then
            return nil
        end
        table.insert(stack, { r = r, i = 0, depth = car.depth, cars = true })
    end
    return stack
end

local function start(mode, places)
    if fault then
        if mode ~= "watch" then
            say(T.fault)
        end
        return false
    end
    local inv = current_inventory()
    if inv ~= last_inv then -- loading screen, other save or other character
        last_inv = inv
        cars = nil
        snapshot = nil
        watcher:reset()
    end
    if not inv then
        return false
    end
    local stack = mode == "watch" and cars_stack(inv) or nil
    local whole = stack == nil
    if whole then
        local root = find_root(inv)
        if fault then
            return false
        end
        if not root then
            if mode ~= "watch" then
                say(T.failed)
            end
            return false
        end
        stack = { { r = root, i = 0, depth = 0 } }
    end
    job = { mode = mode, places = places, inv = inv, stack = stack, whole = whole, cars = {}, trunks = {}, found = {}, read = 0 }
    return not fault
end

local learn -- further down

local function check(found)
    local p = plan
    local now = Core.totals(found)
    if not Core.same_totals(p.totals, now) then
        if not p.checked_twice then -- the game may still be working off the last transfer
            p.checked_twice = true
            p.wait = WAIT_BEFORE_CHECK
            return
        end
        for item, n in pairs(p.totals) do
            if now[item] ~= n then
                log(string.format("%s: %.0f before, %.0f now", Core.name(item), n, now[item] or 0))
            end
        end
        plan = nil
        watcher:accept(found)
        say(T.changed)
        return
    end
    plan = nil
    watcher:accept(found)
    local freed = p.bags - #found
    if p.stopped then
        say(T.stopped)
    elseif p.unknown then
        say(string.format(T.partial, freed, p.unknown))
    else
        say(string.format(T.merged, freed))
    end
end

local function make_plan(done)
    local places = done.places
    if places == "trunks" then
        places = {}
        for _, bag in ipairs(done.found) do
            if bag.trunk then
                places[bag.place] = true
            end
        end
    end
    local result = Core.plan(done.found, places, not options.mix)
    if #result.moves == 0 then
        watcher:accept(done.found)
        log("trunk checked, nothing to move" .. (result.unknown and ", size unknown: " .. result.unknown or ""))
        return
    end
    plan = { inv = done.inv, moves = result.moves, unknown = result.unknown, totals = Core.totals(done.found),
        bags = #done.found, i = 1, wait = 0 }
    busy(T.moving)
end

local function finish()
    local done = job
    job = nil
    if done.read >= MAX_RECORDS then
        plan = nil
        if done.mode == "watch" then
            auto = false -- would fail every time
            page:set_toggle("auto", false)
        end
        say(T.failed)
        return
    end
    if done.whole then
        cars = done.cars
    end
    if done.mode == "watch" then
        learn(done)
    end
    snapshot, trunks = done.found, done.trunks
    snapshot_visit = at_trunk and visit or nil
    if done.mode == "watch" then
        local places = watcher:observe(done.found)
        if places and auto then
            start("auto", places)
        end
    elseif done.mode == "check" then
        check(done.found)
    else
        make_plan(done)
    end
end

local function step()
    for _ = 1, job.mode == "watch" and READS_PER_TICK_WATCH or READS_PER_TICK do
        local top = job.stack[#job.stack]
        if not top or job.read >= MAX_RECORDS then
            finish()
            return
        end
        if top.i >= top.r.kids then
            table.remove(job.stack)
        else
            local child = read_child(job.inv, top.r.guid, top.i)
            if fault then
                return
            end
            top.i += 1
            job.read += 1
            if child and child.slot == SLOT_LOOT and top.bag then
                local below = job.stack[#job.stack - 1] -- the trunk
                local bag = read_bag(job.inv, top.r, top.cars == true, below and below.r)
                if not bag then
                    return
                end
                table.insert(job.found, bag)
                table.remove(job.stack)
            elseif child then
                if top.cars and child.slot == SLOT_TRUNK then
                    job.trunks[child.id] = top.r.id
                end
                if child.item == ITEM_CARS and not top.cars then
                    table.insert(job.cars, { guid = child.guid, depth = top.depth + 1 })
                end
                if child.kids > 0 and top.depth < MAX_DEPTH and child.item ~= ITEM_WARDROBE then
                    table.insert(job.stack, { r = child, i = 0, depth = top.depth + 1,
                        cars = top.cars or child.item == ITEM_CARS, bag = top.cars or top.r.item == ITEM_CARRIED })
                end
            end
        end
    end
end

-- ---------------------------------------------------------------------------------------------------------------------
-- Moving
-- ---------------------------------------------------------------------------------------------------------------------

local function send(inv, m)
    -- Look again right before the call: both records must still be what the search saw.
    if current_inventory() ~= inv then
        log("another character or save, rest skipped")
        return false
    end
    local now, target = read_record(inv, m.loot.guid), read_record(inv, m.to.r.guid)
    if fault then
        return false
    end
    if not now or not target or now.item ~= m.loot.item or now.slot ~= SLOT_LOOT or now.quantity < m.n
        or now.parent_id ~= m.from.id or target.item ~= m.to.r.item or target.parent_id ~= m.to.place then
        log("the bags changed in between, rest skipped")
        return false
    end
    -- (from inventory, to inventory, loot GUID, quantity, target bag GUID, slot, 16 bytes result)
    local out = buffer.create(32)
    local ok = N("INVENTORY::_INVENTORY_TRANSFER_ITEM", "i32,i32,buf,i64,buf,u32,buf->b",
        inv, inv, m.loot.guid, m.n, m.to.r.guid, SLOT_LOOT, out)
    log(string.format("MOVE %.0fx %s from %s to %s: %s", m.n, Core.name(m.loot.item), m.from.id, m.to.id, tostring(ok)))
    return ok == true
end

-- One transfer at a time, then a new search that compares the loot with what was there before.
local function work_off(dt)
    plan.wait -= dt
    if plan.wait > 0 then
        return
    end
    local m = plan.moves[plan.i]
    if m and not plan.stopped then
        local ok = send(plan.inv, m)
        if fault then
            return
        end
        plan.stopped = not ok
        plan.i += 1
        plan.wait = (plan.stopped or plan.i > #plan.moves) and WAIT_BEFORE_CHECK or WAIT_AFTER_MOVE
        return
    end
    if not start("check") then
        plan = nil
        if message then -- start() has not said anything itself
            say(T.failed)
        end
    end
end

-- ---------------------------------------------------------------------------------------------------------------------
-- The prompt at the trunk
-- ---------------------------------------------------------------------------------------------------------------------

-- Like N(), but a failure only turns the prompt off. Returns up to three values.
local function P(name, sig, ...)
    if prompt_off or fault then
        return nil
    end
    local ok, a, b, c = pcall(vise.native.call, name, sig, ...)
    if not ok then
        prompt_off = true
        log("prompt disabled, " .. name .. " failed: " .. string.sub(tostring(a), 1, 150))
        return nil
    end
    return a, b, c
end

-- For the movement: a failure turns off nothing else. Returns up to three values.
local function G(name, sig, ...)
    if gesture_off then
        return nil
    end
    local ok, a, b, c = pcall(vise.native.call, name, sig, ...)
    if not ok then
        gesture_off = true
        log("movement disabled, " .. name .. " failed: " .. string.sub(tostring(a), 1, 150))
        return nil
    end
    return a, b, c
end

local function gesture_stop()
    if gesture then
        local ped = gesture.ped
        gesture = nil
        if vise.native.handle_valid(ped) then
            pcall(vise.anim.stop, ped, GESTURE_DICT, GESTURE_CLIP, 0.3)
        end
    end
end

-- Has to be asked for some time before it is needed
local function gesture_load()
    if options.movement and vise.anim and not gesture_off then
        local ok, loaded = pcall(vise.anim.has_dict_loaded, GESTURE_DICT)
        if ok and not loaded then
            ok = pcall(vise.anim.request_dict, GESTURE_DICT)
        end
        gesture_off = not ok
    end
end

-- Only at an open trunk and facing the car: nobody rummages through a closed lid or the air.
local function gesture_start()
    if not options.movement or not vise.anim or gesture_off or gesture then
        return
    end
    local ped = G("PLAYER::PLAYER_PED_ID", "->h")
    if not ped or not vise.native.handle_valid(ped) or not vise.native.handle_valid(car) then
        return
    end
    local lid = G("VEHICLE::GET_VEHICLE_DOOR_ANGLE_RATIO", "h,i32->f32", car, 5) or 0
    log(string.format("trunk open: %.2f", lid))
    if lid < LID_OPEN then
        log("no movement: trunk closed")
        return
    end
    local px, py = G("ENTITY::GET_ENTITY_COORDS", "h,b->v3", ped, true)
    local fx, fy = G("ENTITY::GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS", "h,v3->v3", ped, 0, 1, 0)
    local cx, cy = G("ENTITY::GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS", "h,v3->v3", car, 0, 0, 0)
    if not (px and py and fx and fy and cx and cy) then
        return
    end
    local dx, dy = cx - px, cy - py
    if (fx - px) * dx + (fy - py) * dy < 0.6 * math.sqrt(dx * dx + dy * dy) then -- more than about 50 degrees off
        log("no movement: not facing the car")
        return
    end
    local ok, loaded = pcall(vise.anim.has_dict_loaded, GESTURE_DICT)
    if not ok or not loaded then
        log("no movement: not loaded")
        return
    end
    local played, result = pcall(vise.anim.play, ped, GESTURE_DICT, GESTURE_CLIP, { blend_in = 0.25, blend_out = 0.3, loop = true })
    if played and result and result.status == "playing" then
        gesture = { ped = ped, time = 0 }
        log("movement started")
    else
        log("no movement: " .. (played and tostring(result and result.status) or tostring(result)))
    end
end

-- Ends with the work, but not in the middle of a movement. Walking away, an error or a new character ends it at once.
local function gesture_update(dt)
    if not gesture then
        return
    end
    gesture.time += dt
    local working = plan or (job and job.mode ~= "watch")
    if not working and not gesture.finish then
        gesture.finish = math.max(math.ceil(gesture.time / GESTURE_LENGTH), 1) * GESTURE_LENGTH
    end
    if fault or not at_trunk or gesture.time >= math.min(gesture.finish or GESTURE_MAX, GESTURE_MAX) then
        log(string.format("movement over after %.1f s", gesture.time))
        gesture_stop()
    end
end

local function hide_prompt()
    if prompt_id then
        pcall(vise.gameui.prompt_hide, prompt_id)
    end
    prompt_id, prompt_place, prompt_bright = nil, nil, nil
end

-- Why there is a prompt or not, in the log whenever it changes
local last_reason = nil
local function reason(text)
    if text ~= last_reason then
        last_reason = text
        log("prompt: " .. text)
    end
end

local function set_bright(bright)
    if prompt_id and prompt_bright ~= bright then
        prompt_bright = bright
        P("HUD::_UI_PROMPT_SET_ENABLED", "i32,b->", prompt_id, bright)
        if prompt_off then
            hide_prompt()
        end
    end
end

local function darken()
    if options.nothing then
        set_bright(false)
    else
        hide_prompt()
    end
end

local function valid(entity)
    return type(entity) == "string" and entity ~= NO_ENTITY and vise.native.handle_valid(entity) == true
end

-- Is the player on foot right behind the car?
local function behind(ped, car)
    local px, py, pz = P("ENTITY::GET_ENTITY_COORDS", "h,b->v3", ped, true)
    local cx, cy, cz = P("ENTITY::GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS", "h,v3->v3", car, 0, 0, 0)
    local bx, by, bz = P("ENTITY::GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS", "h,v3->v3", car, 0, -1, 0)
    if not (px and py and pz and cx and cy and cz and bx and by and bz) then
        return false
    end
    local dx, dy, dz = px - cx, py - cy, pz - cz
    bx, by = bx - cx, by - cy
    local back = dx * bx + dy * by
    local side = math.abs(dx * by - dy * bx)
    return back > 1.5 and back < 4.5 and side < 1.3 and math.abs(dz) < 2
end

-- ---------------------------------------------------------------------------------------------------------------------
-- The game's own cards of the current cars, one per character, the ones its Scooter Bros app shows. Each names the car in
-- the world and its number in the inventory. Only read, with VISE's checked reads, and only in the version of the game the
-- places below are from. Everything read is checked again; if anything is different, the mod goes by what it has seen.
-- ---------------------------------------------------------------------------------------------------------------------
local IMAGE_SIZE, IMAGE_TIME = 0xB06D000, 0x6AF783D4 -- of 1.0.2.1
-- Windows puts the image anywhere in this range, on a multiple of 64 KB, usually the same until Windows is restarted.
local LOW, HIGH, STRIDE = 0x7FF000000000, 0x800000000000, 0xB000000 -- a stride is a bit less than the image
local CARDS_AT, CARDS_WAY = 0x98C17E0, { 0x28, 0x60, 0x8 }
local CARD_CAR, CARD_HANDLE = 0xB8, 0xF8
local READS = 3 -- per tick, one takes about 0.2 ms
local reader = { step = "saved", wait = 0, broken = 0 }

local function u64(b, at)
    return buffer.readu32(b, at) + buffer.readu32(b, at + 4) * 4294967296
end

local function read(address, size)
    if address < 0x10000 or address >= 2 ^ 47 then
        return nil
    end
    return vise.memory.read(address, size)
end

local function is_image(address)
    local b = read(address, 0x40)
    if not b or buffer.readu16(b, 0) ~= 0x5A4D then
        return false
    end
    local pe = read(address + buffer.readu32(b, 0x3C), 0x54)
    return pe ~= nil and buffer.readu32(pe, 0) == 0x4550 and buffer.readu32(pe, 8) == IMAGE_TIME
        and buffer.readu32(pe, 0x50) == IMAGE_SIZE
end

local function cards_failed(why)
    cards = false
    log("current cars cannot be read, " .. why .. ": going by the cars used")
end

local function read_cards_step()
    local r = reader
    if r.step == "saved" then
        local known, saved = pcall(vise.storage.get, "image")
        local base = known and type(saved) == "string" and tonumber(saved, 16)
        if base and is_image(base) then
            r.base, r.step = base, "way"
        else
            r.step, r.probe = "probe", LOW
        end
    elseif r.step == "probe" then -- any module here?
        if r.probe >= HIGH then
            r.dead = true
            cards_failed("other version of the game or of LMB")
            return
        end
        r.at, r.probe = r.probe, r.probe + STRIDE
        if read(r.at, 8) then
            r.step, r.stop = "walk", r.at - IMAGE_SIZE
        end
    elseif r.step == "walk" then -- down to its first bytes
        local b = read(r.at, 4)
        if b and buffer.readu16(b, 0) == 0x5A4D then
            r.step = "probe"
            if is_image(r.at) then
                r.base, r.step = r.at, "way"
                pcall(vise.storage.set, "image", string.format("%X", r.base))
            end
        else
            r.at -= 0x10000
            if r.at < r.stop then
                r.step = "probe"
            end
        end
    elseif r.step == "way" then
        r.i = (r.i or 0) + 1
        local b = read(r.i == 1 and r.base + CARDS_AT or r.p + CARDS_WAY[r.i - 1], 8)
        r.p = b and u64(b, 0) or 0
        if r.p == 0 then -- also while a save is loading
            r.i, r.wait = nil, 1
            r.broken += 1
            cards = cards and {} or cards
            if r.broken == 60 then -- tried again all the same: the player may just be in the menu
                cards_failed("not where they were")
            end
        elseif r.i > #CARDS_WAY then
            r.i, r.step = nil, "list"
        end
    elseif r.step == "list" then
        local b = read(r.p, 0x800)
        r.todo, r.found, r.step = {}, {}, "cards"
        for at = 0, b and 0x7F8 or -1, 8 do
            local card = u64(b, at)
            if card >= 0x10000 and card < 2 ^ 47 and card % 8 == 0 and not table.find(r.todo, card) then
                table.insert(r.todo, card)
            end
        end
    else
        local card = table.remove(r.todo)
        local b = card and read(card, CARD_HANDLE + 16)
        if b and buffer.readu32(b, CARD_CAR) == 0x80000000 and buffer.readu32(b, CARD_CAR + 4) == 0 then
            local handle = buffer.readstring(b, CARD_HANDLE, 16)
            if valid(handle) then
                table.insert(r.found, { car = handle, id = guid_text(b, CARD_CAR) })
            end
        elseif not card then
            local names = {}
            for _, c in ipairs(r.found) do
                table.insert(names, string.sub(c.id, 19))
            end
            table.sort(names)
            local text = #names > 0 and table.concat(names, ", ") or "none"
            if text ~= r.said then
                r.said = text
                log("current cars: " .. text)
            end
            cards, r.found, r.step, r.wait, r.broken = r.found, nil, "way", 1, 0
        end
    end
end

local function read_cards(dt)
    if reader.dead or fault then
        return
    elseif not vise.memory or not vise.memory.read then
        reader.dead = true
        cards_failed("this VISE has no checked reads")
        return
    end
    reader.wait -= dt
    for _ = 1, READS do
        if reader.wait > 0 or reader.dead then
            return
        end
        local ok, problem = pcall(read_cards_step)
        if not ok then
            reader.dead = true
            cards_failed(string.sub(tostring(problem), 1, 120))
        end
    end
end

-- The car the player stands behind on foot, or nil. Without the cards only cars used before: there is no safe way to look for others.
-- VEHICLE::GET_CLOSEST_VEHICLE crashed the game (it fails while a car is being loaded), VISE's _POOL_ searches stop it
-- for 0.15 seconds each.
local function car_ahead(ped)
    if last_car ~= used[1] and valid(last_car) then
        local at = table.find(used, last_car)
        if at then
            table.remove(used, at)
        end
        table.insert(used, 1, last_car)
        used[9] = nil
    end
    if P("PED::IS_PED_ON_FOOT", "h->b", ped) ~= true then
        return nil
    end
    if cards ~= false then
        for _, c in ipairs(cards or {}) do
            if valid(c.car) and behind(ped, c.car) then
                return c.car, c.id
            end
        end
        return nil
    end
    for _, known in ipairs(used) do
        if valid(known) and behind(ped, known) then
            return known
        end
    end
    return nil
end

local function model_of_car()
    return tostring(P("ENTITY::GET_ENTITY_MODEL", "h->u64", car))
end

-- Which trunk of the inventory belongs to the car? Its card says so. Without the cards the game does not: the numbers differ, most cars have the same kind
-- of trunk, and the trunk of the car itself looks empty even when it is not. So only what the mod has seen counts.
local function trunk_of_car()
    if cards ~= false then
        for place, id in pairs(trunks) do
            if id == car_id then
                return place
            end
        end
        return nil
    end
    local place = car_trunk[car]
    if not place then
        place = learned[model_of_car()]
        for other, taken in pairs(car_trunk) do
            if taken == place and valid(other) then
                return nil -- that car is still around, this is only one like it
            end
        end
        if place and trunks[place] and car == last_car then
            car_trunk[car] = place
        end
    end
    return place and trunks[place] and place or nil
end

-- Asked several times a second, but only worked out again after a new look at the bags
local checked = {}
local function untidy(place)
    if checked.snapshot ~= snapshot or checked.mix ~= options.mix then
        checked = { snapshot = snapshot, mix = options.mix, places = {} }
    end
    if checked.places[place] == nil then
        checked.places[place] = #Core.plan(snapshot, { [place] = true }, not options.mix).moves > 0
    end
    return checked.places[place]
end

-- For a car whose trunk is not known: is there nothing to tidy whichever trunk it is?
local function all_tidy()
    local model, others = model_of_car(), {}
    for m, place in pairs(learned) do
        if place and m ~= model then
            others[place] = true
        end
    end
    for _, bag in ipairs(snapshot) do
        if bag.trunk and not others[bag.place] and untidy(bag.place) then
            return false
        end
    end
    return true
end

-- A bag was put in or taken out while the player stood at the car all the time: that is the trunk of this car.
function learn(done)
    if cards ~= false or not at_trunk or not snapshot or snapshot_visit ~= visit or not valid(car) then
        return
    end
    local change = {}
    for _, bag in ipairs(snapshot) do
        change[bag.id] = bag.trunk and bag.place or nil
    end
    local places = {}
    for _, bag in ipairs(done.found) do
        if bag.trunk then
            if change[bag.id] == bag.place then
                change[bag.id] = nil
            else
                places[bag.place] = true
            end
        end
    end
    for _, place in pairs(change) do
        places[place] = true
    end
    local place = next(places)
    if not place or next(places, place) or not trunks[place] or not done.trunks[place] then
        return -- nothing, two trunks at once, or a car that just came out of the garage
    end
    local model = model_of_car()
    if car_trunk[car] == place and learned[model] ~= nil then
        return
    end
    for other, taken in pairs(car_trunk) do
        if taken == place then
            car_trunk[other] = nil
        end
    end
    car_trunk[car] = place
    if learned[model] == nil then
        learned[model] = place
    elseif learned[model] ~= place then
        learned[model] = false -- two cars of this model
    end
    pcall(vise.storage.set, "cars", learned)
    log("trunk " .. place .. " belongs to car model " .. model .. (learned[model] and "" or ", which there are two of"))
end

-- Motorcycles and the like have no doors. If the game does not say, it counts as a car.
local doors = {}
local function has_doors()
    if doors.car ~= car then
        local ok, n = pcall(vise.native.call, "VEHICLE::GET_NUMBER_OF_VEHICLE_DOORS", "h->i32", car)
        doors = { car = car, any = not ok or type(n) ~= "number" or n > 0 }
        log("doors of the vehicle: " .. tostring(n))
    end
    return doors.any
end

-- One line per bag, VISE cuts long ones
local function describe(place)
    for _, bag in ipairs(snapshot) do
        if bag.place == place then
            local f, loot = Core.fill(bag), {}
            for _, stack in ipairs(bag.stacks) do
                table.insert(loot, string.format("%.0fx %s", stack.quantity, Core.name(stack.item)))
            end
            table.insert(listing, "  " .. (f and string.format("%.0f %%", f * 100) or "?") .. ": " .. table.concat(loot, ", "))
        end
    end
end

local function update_prompt(dt)
    if prompt_off or fault or not vise.gameui or not vise.gameui.prompt then
        return
    end
    if prompt_id then
        local pressed, problem = vise.gameui.prompt_pressed(prompt_id)
        if problem then -- the game drops prompts, for example after loading
            hide_prompt()
        elseif pressed == true and prompt_bright then
            local place = prompt_place
            darken()
            if not plan and (not job or job.mode == "watch") then
                job = nil
                if start("auto", { [place] = true }) then
                    gesture_start()
                end
            end
            return
        end
    end
    prompt_timer += dt
    if prompt_timer < TRUNK_CHECK_EVERY then
        return
    end
    local passed = prompt_timer
    prompt_timer = 0
    local ped = P("PLAYER::PLAYER_PED_ID", "->h")
    if not valid(ped) then
        hide_prompt()
        return
    end
    last_car = P("PLAYER::GET_PLAYERS_LAST_VEHICLE", "->h")
    local ahead, id = car_ahead(ped)
    local was = at_trunk
    if ahead and (ahead ~= car or id ~= car_id) then
        car, car_id = ahead, id
        was = false
        behind_for = 0
        hide_prompt()
    end
    at_trunk = ahead ~= nil
    if at_trunk and not was then
        visit += 1
        if not (cars and #cars == 0) then
            watch_timer = WATCH_EVERY -- look at once, a car may just have come out of the garage
        end
    end
    behind_for = at_trunk and behind_for + passed or 0
    if prompt_off or behind_for < BEHIND_FOR then
        if not at_trunk then
            reason("not behind the car")
        end
        hide_prompt()
        return
    end
    if plan or (job and job.mode ~= "watch") then -- at work
        darken()
        return
    end
    if not snapshot then
        reason("bags not read yet")
        hide_prompt()
        return
    elseif not has_doors() then
        reason("no doors, no trunk")
        hide_prompt()
        return
    end
    local place = trunk_of_car()
    if not place and (cards ~= false or car ~= last_car or not all_tidy()) then -- never claim what is not certain
        reason("hidden, trunk of this car not known, model " .. model_of_car() .. (car == last_car and ", one is untidy" or ""))
        hide_prompt()
        return
    end
    local bright = place ~= nil and untidy(place)
    if bright then
        gesture_load()
    elseif not options.nothing then
        reason("nothing to tidy, not shown")
        hide_prompt()
        return
    end
    local text = bright and T.prompt or T.prompt_nothing
    if prompt_id and prompt_place == place and prompt_text == text then
        set_bright(bright)
        return
    end
    hide_prompt()
    local ok, id = pcall(vise.gameui.prompt, text) -- for A; the text cannot be changed later
    if ok and type(id) == "number" then
        prompt_id, prompt_place, prompt_text = id, place, text
        prompt_tries = 0
        local text_shown = bright and "shown bright" or "shown dark, nothing to tidy"
        local why = text_shown .. (place and ", trunk " .. place or ", in any trunk this can be")
        if why ~= last_reason and place then
            describe(place)
        end
        reason(why)
        set_bright(bright)
    else
        reason("the game made none")
        prompt_tries += 1
        if prompt_tries >= 50 then
            prompt_off = true
            log("prompt disabled, the game does not show it")
        end
    end
end

-- ---------------------------------------------------------------------------------------------------------------------
-- Menu and main loop
-- ---------------------------------------------------------------------------------------------------------------------

local enabled = true

local function publish_vw_state()
    if vise.events and vise.events.emit then
        local mode = if not enabled then "off" elseif auto then "auto" else "manual"
        pcall(vise.events.emit, "smart_trunk:state", { mode = mode })
    end
end

local function set_auto(on)
    auto = on
    watcher:reset()
    tidy_trunks = on -- also what was put in while it was off
    pcall(vise.storage.set, "auto", on)
    log("automatic " .. (on and "on" or "off"))
    publish_vw_state()
end

local function set_vw_mode(m)
    if m == "off" then
        enabled = false
        auto = false
        tidy_trunks = false
        job = nil
        plan = nil
        hide_prompt()
        pcall(vise.storage.set, "enabled", false)
        pcall(vise.storage.set, "auto", false)
        if page then page:set_toggle("auto", false) end
        log("disabled via ViceWaves F3")
        publish_vw_state()
    elseif m == "auto" then
        enabled = true
        pcall(vise.storage.set, "enabled", true)
        set_auto(true)
        if page then page:set_toggle("auto", true) end
    else
        enabled = true
        pcall(vise.storage.set, "enabled", true)
        set_auto(false)
        if page then page:set_toggle("auto", false) end
    end
end

if vise.events and vise.events.on then
    vise.events.on("vicewaves:smart_trunk", function(d)
        if type(d) ~= "table" then return end
        if d.action == "query" then
            publish_vw_state()
        elseif d.mode == "off" or d.mode == "manual" or d.mode == "auto" then
            set_vw_mode(d.mode)
        end
    end)
end

-- True once on the second tap
local function pad_toggled(dt)
    local down = vise.input.pad_is_down
    if not down then -- a VISE without gamepad functions
        return false
    end
    pad_tap_left = math.max(pad_tap_left - dt, 0)
    local is_down = down(PAD_TAP_BUTTON)
    local tapped = is_down and not pad_was_down
    pad_was_down = is_down
    if not down(PAD_HOLD_BUTTON) then
        pad_tap_left = 0
        return false
    end
    if not tapped then
        return false
    end
    if pad_tap_left > 0 then
        pad_tap_left = 0
        return true
    end
    pad_tap_left = PAD_TAP_TIME
    return false
end

local function build_menu()
    local ok, hash = pcall(vise.native.call, "LOCALIZATION::GET_CURRENT_LANGUAGE", "->u32")
    if ok then
        for _, name in ipairs({ "pt", "pt-br" }) do
            if vise.joaat(name) == hash then
                T = TEXTS["pt"]
            end
        end
    end
    local read_en, saved_en = pcall(vise.storage.get, "enabled")
    if read_en and type(saved_en) == "boolean" then
        enabled = saved_en
    end
    local read, saved = pcall(vise.storage.get, "auto")
    if read and type(saved) == "boolean" then
        auto = saved
    end
    local known, saved_cars = pcall(vise.storage.get, "cars")
    if known and type(saved_cars) == "table" then
        learned = saved_cars
    end
    page = bridge:add_menu("smart_trunk", "Smart Trunk", T.desc)
    page:add_toggle("auto", T.auto, T.auto_desc, auto, set_auto)
    for _, name in ipairs({ "nothing", "mix", "movement", "shortcut" }) do
        local found, value = pcall(vise.storage.get, name)
        if found and type(value) == "boolean" then
            options[name] = value
        end
        page:add_toggle(name, T[name], T[name .. "_desc"], options[name], function(on)
            options[name] = on
            pcall(vise.storage.set, name, on)
            log("option " .. name .. " " .. (on and "on" or "off"))
        end)
    end
    bridge:sync(true)
    publish_vw_state()
end

vise.on_tick(function(dt)
    if message_left > 0 then
        message_left -= dt
    end
    if not vise.native.available() then
        return
    end
    if not page then
        build_menu()
    end
    poll_timer += dt
    if poll_timer >= MENU_POLL_S then
        poll_timer = 0
        bridge:poll()
    end
    if options.shortcut and pad_toggled(dt) then
        if fault then
            say(T.fault)
        else
            set_auto(not auto)
            page:set_toggle("auto", auto) -- the menu shows the same
            say(auto and T.auto_on or T.auto_off)
        end
    end
    if bridge:is_dirty() then
        bridge:sync(false)
    end
    for _ = 1, math.min(#listing, LINES_PER_TICK) do
        log(table.remove(listing, 1))
    end
    if not enabled then
        hide_prompt()
        return
    end
    read_cards(dt)
    update_prompt(dt)
    gesture_update(dt)
    if job then
        step()
    elseif plan then
        work_off(dt)
    elseif tidy_trunks and not fault then
        tidy_trunks = false
        start("auto", "trunks")
    elseif (auto or at_trunk) and not fault then
        watch_timer += dt
        if watch_timer >= (not snapshot and FIRST_LOOK_AFTER or cars and #cars == 0 and FIND_CARS_EVERY or WATCH_EVERY) then
            watch_timer = 0
            start("watch")
        end
    end
end)

vise.ui.on_hud(function()
    if message and message_left > 0 then
        vise.ui.draw_rect(24, 60, math.max(vise.ui.measure_text(message), 200) + 20, 30, 0.05, 0.07, 0.12, 0.8, 6.0)
        vise.ui.draw_text(34, 67, message, 1.0, 0.75, 0.25, 1.0)
    end
end)

if vise.on_unload then
    vise.on_unload(function(why)
        hide_prompt()
        if why ~= "shutdown" then
            gesture_stop()
            if vise.anim then
                pcall(vise.anim.release_dict, GESTURE_DICT)
            end
        end
    end)
end
log("1.1.0 loaded")

-- MIT License
--
-- Copyright (c) 2026 NaveeleaL (Merge Da Bags)
-- Copyright (c) 2026 Jonas (Smart Trunk)
--
-- Permission is hereby granted, free of charge, to any person obtaining a copy
-- of this software and associated documentation files (the "Software"), to deal
-- in the Software without restriction, including without limitation the rights
-- to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
-- copies of the Software, and to permit persons to whom the Software is
-- furnished to do so, subject to the following conditions:
--
-- The above copyright notice and this permission notice shall be included in all
-- copies or substantial portions of the Software.
--
-- THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
-- IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
-- FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
-- AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
-- LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
-- OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
-- SOFTWARE.
