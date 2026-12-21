-- ViceWaves Club Dancers (`scripts/vicewaves_club_dancers.luau`)
-- Mistura natural na pista das boates:
--   * Maioria com dancas nativas mocap do proprio GTA VI (`TASK_START_SCENARIO_IN_PLACE_HASH`)
--   * No maximo 3 NPCs com grooves estacionarios calmos e bem desacelerados (`0.52 - 0.72x`)
--     via `vi-emotes-pose.asi`, SEM tocar nenhuma musica embutida dos emotes.
--
-- Filtros rigorosos (so pessoas EM PE na pista central — nunca bancos, sofas ou bar):
--   * Mesmo interior e mesmo salao principal (`room_key`) da boate
--   * Altura exata do piso da pista (`|z - club.z| <= 0.32m`) e raio central (`<= 9.0m`)
--   * Rejeita no ar, anexado a objeto/ped/veiculo, bebendo, no celular, andando/correndo ou inclinado
--   * Verificacao esqueletica real (`SKEL_Head`, `SKEL_L_Thigh`, `SKEL_L_Calf`, `SKEL_L_Foot`):
--     exige femur vertical (`thigh_z - calf_z >= 0.28`) e estatura em pe (`head_z - foot_z >= 1.32`)
--   * Pula grupos PROSTITUTE, COP, SECURITY_GUARD e PRIVATE_SECURITY
--   * Ciclo humano "Danca (28-55s) -> Descansa (18-38s)" e zero repeticao simultanea
--
-- Tecla opcional:
--   F7 -> Liga/desliga os dancadores individuais na pista

--!strict

local MAX_DANCERS = 8
local MAX_POSE_DANCERS = 3
local POSE_PICK_CHANCE = 0.35
local SCAN_INTERVAL = 2.5
local MONITOR_INTERVAL = 0.5
local FLOOR_Z_TOL = 0.32
local FLOOR_RADIUS = 9.0
local CLUB_ACTIVE_DIST = 26.0
local MIN_DANCE_SECS = 28.0
local MAX_DANCE_SECS = 55.0
local MIN_REST_SECS = 18.0
local MAX_REST_SECS = 38.0
local SCAN_RADIUS = 12.0
local RATE_JITTER = 0.03
local RATE_MIN = 0.52
local RATE_MAX = 0.72
local RATE_RESYNC_TICKS = 4 -- re-envia `rate` nos primeiros ~2s (MONITOR_INTERVAL = 0.5)

type NativeDanceSpec = {
    name: string,
    hash: number,
    gender: string, -- "F" (mulheres), "U" (ambos)
}

type PoseDanceSpec = {
    clip: string,
    rate: number,
    gender: string, -- "F" (mulheres), "M" (homens), "U" (ambos)
}

-- Dancas nativas mocap de balada do GTA VI (hashes verificados de `vi_emotes_list.luau`).
-- Zero cringe, bebado ou twerk de palco.
local NATIVE_DANCE_POOL: { NativeDanceSpec } = {
    -- Unissex (homens e mulheres)
    { name = "stand_dance_techno_low", hash = 0x431C74E2, gender = "U" },
    { name = "stand_dance_techno_med", hash = 0x7785B0CE, gender = "U" },
    { name = "stand_dance_techno_high", hash = 0xAF92DD46, gender = "U" },
    { name = "stand_dance_techno_handsinair_low", hash = 0xBC467459, gender = "U" },
    { name = "stand_dance_techno_handsinair_med", hash = 0xB99AA242, gender = "U" },
    { name = "stand_dance_hiphop_low", hash = 0x24B4D1A8, gender = "U" },
    { name = "stand_dance_hiphop_med", hash = 0x2D4B22B4, gender = "U" },
    { name = "stand_dance_hiphop_high", hash = 0xA9227024, gender = "U" },
    { name = "stand_dance_latin_low", hash = 0x77B9DB1C, gender = "U" },
    { name = "stand_dance_latin_med", hash = 0x562CB17D, gender = "U" },
    { name = "stand_dance_rock_low", hash = 0x34958448, gender = "U" },
    { name = "stand_dance_rock_med", hash = 0x6BDDE801, gender = "U" },

    -- Femininas
    { name = "stand_dance_techno_sexy_low", hash = 0x05FC4868, gender = "F" },
    { name = "stand_dance_techno_sexy_med", hash = 0x84B11560, gender = "F" },
    { name = "stand_dance_techno_sexy_high", hash = 0xEB184842, gender = "F" },
    { name = "stand_dance_hiphop_sexy_low", hash = 0x07A03705, gender = "F" },
    { name = "stand_dance_hiphop_sexy_med", hash = 0x332BA4D4, gender = "F" },
    { name = "stand_dance_hiphop_sexy_high", hash = 0xCB4A4E11, gender = "F" },
    { name = "stand_dance_latin_sexy_low", hash = 0xC698A304, gender = "F" },
    { name = "stand_dance_latin_sexy_high", hash = 0x1A2F6C3C, gender = "F" },
    { name = "stand_dance_rock_sexy_low", hash = 0x183B34EE, gender = "F" },
    { name = "stand_dance_rock_sexy_med", hash = 0x777E1C7E, gender = "F" },
}

-- Apenas 14 grooves estacionarios (`move = false`), calmos e naturais para balada (sem memes/freneticos).
local POSE_DANCE_POOL: { PoseDanceSpec } = {
    { clip = "vibin", rate = 0.66, gender = "U" },
    { clip = "smoothmoves", rate = 0.64, gender = "U" },
    { clip = "laidbackshuffle", rate = 0.62, gender = "U" },
    { clip = "slick", rate = 0.64, gender = "U" },
    { clip = "freemix", rate = 0.62, gender = "U" },
    { clip = "getfunky", rate = 0.60, gender = "U" },
    { clip = "tothebeat", rate = 0.64, gender = "U" },
    { clip = "groovejam", rate = 0.60, gender = "U" },
    { clip = "discofever", rate = 0.58, gender = "U" },
    { clip = "hotlinebling", rate = 0.64, gender = "M" },
    { clip = "hipsdontlie", rate = 0.64, gender = "F" },
    { clip = "midnightsun", rate = 0.66, gender = "F" },
    { clip = "stuck", rate = 0.64, gender = "F" },
    { clip = "shimmer", rate = 0.64, gender = "F" },
}

local FALLBACK_CLUBS = {
    {
        name = "NINE1NINE",
        interior_id = 217089,
        room_key = 199779901,
        x = -676.77,
        y = 499.45,
        z = 2.86,
        range = 54.0,
    },
}

type DancerEntry = {
    handle: string,
    kind: string, -- "native" | "pose"
    key: string, -- scenario name or pose clip
    dance_left: number,
    rate: number,
    rate_syncs_left: number,
    club_key: string,
}

local enabled = false
local pose_ready = false
local hello_timer = 0.5
local hello_attempts = 0
local scan_timer = 0.5
local monitor_timer = 0.5
local prune_timer = 15.0
local elapsed_s = 0.0
local last_club_key = ""

local active_dancers: { [string]: DancerEntry } = {}
local rest_until: { [string]: number } = {}
local pending_peds: { string } = {}
local pending_seen: { [string]: boolean } = {}
local blocked_groups: { [number]: string }? = nil
local bone_hashes: { head: number, l_thigh: number, l_calf: number, l_foot: number }? = nil
local cached_clubs: { any } = {}
local clubs_refresh_timer = 0.0

local function clamp(v: number, lo: number, hi: number): number
    if v < lo then
        return lo
    end
    if v > hi then
        return hi
    end
    return v
end

local function hex_handle(h: string): string
    return (string.gsub(h, ".", function(c)
        return string.format("%02x", string.byte(c))
    end))
end

local function unhex_handle(hex: string): string
    return (string.gsub(hex, "%x%x", function(byte)
        return string.char(tonumber(byte, 16) :: number)
    end))
end

local function read_u64_addr(b: buffer, off: number): number
    return buffer.readu32(b, off + 4) * 4294967296 + buffer.readu32(b, off)
end

local function ensure_blocked_groups()
    if blocked_groups ~= nil or type(vise.joaat) ~= "function" then
        return
    end
    blocked_groups = {
        [vise.joaat("PROSTITUTE")] = "PROSTITUTE",
        [vise.joaat("COP")] = "COP",
        [vise.joaat("SECURITY_GUARD")] = "SECURITY_GUARD",
        [vise.joaat("PRIVATE_SECURITY")] = "PRIVATE_SECURITY",
    }
end

local function ensure_bone_hashes()
    if bone_hashes ~= nil or type(vise.joaat) ~= "function" then
        return
    end
    bone_hashes = {
        head = vise.joaat("SKEL_Head"),
        l_thigh = vise.joaat("SKEL_L_Thigh"),
        l_calf = vise.joaat("SKEL_L_Calf"),
        l_foot = vise.joaat("SKEL_L_Foot"),
    }
end

local function refresh_clubs()
    local next_list: { any } = {}
    local raw = vise.storage.get("saved_clubs")
    if type(raw) == "table" then
        for _, c in ipairs(raw) do
            if type(c) == "table" and type(c.x) == "number" and type(c.y) == "number" and type(c.z) == "number" then
                table.insert(next_list, {
                    name = if type(c.name) == "string" then c.name else "Club",
                    interior_id = tonumber(c.interior_id) or 0,
                    room_key = tonumber(c.room_key) or 0,
                    x = c.x,
                    y = c.y,
                    z = c.z,
                    range = tonumber(c.range) or 52.0,
                })
            end
        end
    end
    if #next_list == 0 then
        cached_clubs = FALLBACK_CLUBS
    else
        cached_clubs = next_list
    end
end

refresh_clubs()

local function club_key(c: any): string
    return string.format("%s@%.1f,%.1f,%.1f", tostring(c.name or "club"), c.x, c.y, c.z)
end

local function get_coords(h: string): (boolean, number, number, number)
    local ok, x, y, z = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", h, true)
    if ok and type(x) == "number" and type(y) == "number" and type(z) == "number" then
        return true, x, y, z
    end
    return false, 0.0, 0.0, 0.0
end

local function get_heading(h: string): number
    local ok, v = pcall(vise.native.call, "ENTITY::GET_ENTITY_HEADING", "h->f32", h)
    return if ok and type(v) == "number" then v else 0.0
end

local function get_interior(h: string): number
    local ok, v = pcall(vise.native.call, "INTERIOR::GET_INTERIOR_FROM_ENTITY", "h->i32", h)
    return if ok and type(v) == "number" then v else 0
end

local function get_room_key(h: string): number
    local ok, v = pcall(vise.native.call, "INTERIOR::GET_ROOM_KEY_FROM_ENTITY", "h->u32", h)
    return if ok and type(v) == "number" then v else 0
end

local function ped_flag(name: string, h: string): boolean
    local ok, r = pcall(vise.native.call, name, "h->b", h)
    return ok and r == true
end

local function in_vehicle(h: string): boolean
    local ok, r = pcall(vise.native.call, "PED::IS_PED_IN_ANY_VEHICLE", "h,b,b,b->b", h, false, false, false)
    return ok and r == true
end

local function is_dead_or_dying(h: string): boolean
    local ok, r = pcall(vise.native.call, "PED::IS_PED_DEAD_OR_DYING", "h,b->b", h, true)
    return ok and r == true
end

local function in_combat(h: string, player_ped: string): boolean
    if ped_flag("PED::IS_PED_IN_MELEE_COMBAT", h) then
        return true
    end
    local ok, r = pcall(vise.native.call, "PED::IS_PED_IN_COMBAT", "h,h->b", h, player_ped)
    return ok and r == true
end

local function is_blocked_group(h: string): boolean
    ensure_blocked_groups()
    if blocked_groups == nil then
        return false
    end
    local ok, gh = pcall(vise.native.call, "PED::GET_PED_RELATIONSHIP_GROUP_HASH", "h->u32", h)
    if ok and type(gh) == "number" and blocked_groups[gh] ~= nil then
        return true
    end
    return false
end

local function get_speed(h: string): number
    local ok, v = pcall(vise.native.call, "ENTITY::GET_ENTITY_SPEED", "h->f32", h)
    return if ok and type(v) == "number" then v else 999.0
end

local function is_tilted(h: string): boolean
    local ok, rx, ry = pcall(vise.native.call, "ENTITY::GET_ENTITY_ROTATION", "h,i32->v3", h, 2)
    if ok and type(rx) == "number" and type(ry) == "number" then
        return math.abs(rx) > 0.16 or math.abs(ry) > 0.16
    end
    return false
end

local function get_bone_z(h: string, hash: number): number?
    local ok_i, idx = pcall(vise.native.call, "PED::GET_PED_BONE_INDEX", "h,u32->i32", h, hash)
    if not ok_i or type(idx) ~= "number" or idx < 0 then
        return nil
    end
    local ok_p, _x, _y, z = pcall(vise.native.call, "ENTITY::GET_WORLD_POSITION_OF_ENTITY_BONE", "h,i32->v3", h, idx)
    if ok_p and type(z) == "number" then
        return z
    end
    return nil
end

-- Confirma postura em pe usando altura real dos ossos:
-- sentado em banco/sofa/banqueta deixa o femur horizontal (thigh_z - calf_z <= 0.18)
-- e a estatura baixa (head_z - foot_z <= 1.15).
local function is_standing_upright(h: string): boolean
    ensure_bone_hashes()
    local bh = bone_hashes
    if bh == nil then
        return true
    end
    local head_z = get_bone_z(h, bh.head)
    local thigh_z = get_bone_z(h, bh.l_thigh)
    local calf_z = get_bone_z(h, bh.l_calf)
    local foot_z = get_bone_z(h, bh.l_foot)
    if head_z ~= nil and thigh_z ~= nil and calf_z ~= nil and foot_z ~= nil then
        if (thigh_z - calf_z) < 0.28 then
            return false
        end
        if (head_z - foot_z) < 1.32 then
            return false
        end
    end
    return true
end

local function set_ped_ambient_lock(h: string, locked: boolean)
    if not vise.native.handle_valid(h) then
        return
    end
    pcall(vise.native.call, "PED::SET_PED_CAN_PLAY_AMBIENT_ANIMS", "h,b->", h, not locked)
    pcall(vise.native.call, "PED::SET_PED_CAN_PLAY_AMBIENT_BASE_ANIMS", "h,b->", h, not locked)
    pcall(vise.native.call, "PED::SET_PED_CAN_PLAY_GESTURE_ANIMS", "h,b->", h, not locked)
end

local function emit_pose_rate(h: string, rate: number)
    if #h == 16 then
        pcall(vise.events.emit, "vi_emotes:pose", {
            cmd = "rate",
            ped = hex_handle(h),
            rate = string.format("%.2f", rate),
        })
    end
end

-- Em vez de `CLEAR_PED_TASKS` (que apaga o cenario da balada e faz o NPC ir embora pela porta),
-- devolvemos um groove calmo nativo de pista para manter o NPC dancando no local.
local function return_to_calm_club_groove(h: string)
    if not vise.native.handle_valid(h) then
        return
    end
    local calm_hash = if math.random() < 0.5 then 0x431C74E2 else 0x24B4D1A8 -- techno_low / hiphop_low
    pcall(
        vise.native.call,
        "TASK::TASK_START_SCENARIO_IN_PLACE_HASH",
        "h,u32,i32,b,u32,f32,b->",
        h, calm_hash, -1, true, 0, get_heading(h), false
    )
end

local function stop_dancer(h: string, send_to_rest: boolean)
    local entry = active_dancers[h]
    if entry ~= nil then
        active_dancers[h] = nil
        if send_to_rest then
            rest_until[h] = elapsed_s + MIN_REST_SECS + math.random() * (MAX_REST_SECS - MIN_REST_SECS)
        end
        if entry.kind == "pose" then
            set_ped_ambient_lock(h, false)
            if #h == 16 then
                pcall(vise.events.emit, "vi_emotes:pose", { cmd = "stop", ped = hex_handle(h) })
            end
        else
            return_to_calm_club_groove(h)
        end
    end
end

local function stop_all_dancers(reason: string?)
    local count = 0
    for h, entry in pairs(active_dancers) do
        count += 1
        if entry.kind == "pose" then
            set_ped_ambient_lock(h, false)
            if #h == 16 then
                pcall(vise.events.emit, "vi_emotes:pose", { cmd = "stop", ped = hex_handle(h) })
            end
        else
            return_to_calm_club_groove(h)
        end
    end
    table.clear(active_dancers)
    table.clear(rest_until)
    if count > 0 and reason ~= nil then
        vise.log(string.format("ViceWaves Dancers: liberados %d NPC(s) (%s)", count, reason))
    end
end

local function active_count(): number
    local n = 0
    for _ in pairs(active_dancers) do
        n += 1
    end
    return n
end

local function active_pose_count(): number
    local n = 0
    for _, entry in pairs(active_dancers) do
        if entry.kind == "pose" then
            n += 1
        end
    end
    return n
end

local function pick_unique_native_dance(is_male: boolean): NativeDanceSpec
    local used: { [string]: boolean } = {}
    for _, entry in pairs(active_dancers) do
        if entry.kind == "native" then
            used[entry.key] = true
        end
    end

    local compatible: { NativeDanceSpec } = {}
    local choices: { NativeDanceSpec } = {}
    for _, spec in ipairs(NATIVE_DANCE_POOL) do
        if spec.gender == "U" or ((not is_male) and spec.gender == "F") then
            table.insert(compatible, spec)
            if not used[spec.name] then
                table.insert(choices, spec)
            end
        end
    end
    if #choices > 0 then
        return choices[math.random(1, #choices)]
    end
    return compatible[math.random(1, #compatible)]
end

local function pick_unique_pose_dance(is_male: boolean): PoseDanceSpec
    local used: { [string]: boolean } = {}
    for _, entry in pairs(active_dancers) do
        if entry.kind == "pose" then
            used[entry.key] = true
        end
    end

    local compatible: { PoseDanceSpec } = {}
    local choices: { PoseDanceSpec } = {}
    for _, spec in ipairs(POSE_DANCE_POOL) do
        if spec.gender == "U" or (is_male and spec.gender == "M") or ((not is_male) and spec.gender == "F") then
            table.insert(compatible, spec)
            if not used[spec.clip] then
                table.insert(choices, spec)
            end
        end
    end
    if #choices > 0 then
        return choices[math.random(1, #choices)]
    end
    return compatible[math.random(1, #compatible)]
end

local function jittered_rate(base_rate: number): number
    local jitter = (math.random() * 2.0 - 1.0) * RATE_JITTER
    return clamp(base_rate + jitter, RATE_MIN, RATE_MAX)
end

-- Dispara somente animacao corporal no slot do NPC — ZERO `music_play`!
-- IMPORTANTE (verificado em vi-emotes-pose.asi 0x17921..0x17935):
-- manter `sync = "1"` e `player = "0"` para usar slot de NPC (nunca slot 0 do jogador).
local function start_pose_dancer(h: string, clip: string, rate: number, ckey: string, keep_duration: number?)
    local hex = hex_handle(h)
    set_ped_ambient_lock(h, true)
    pcall(vise.events.emit, "vi_emotes:pose", {
        cmd = "play",
        clip = clip,
        ped = hex,
        loop = "1",
        sync = "1",
        player = "0",
        keep_phase = "0",
    })
    emit_pose_rate(h, rate)
    active_dancers[h] = {
        handle = h,
        kind = "pose",
        key = clip,
        dance_left = keep_duration or (MIN_DANCE_SECS + math.random() * (MAX_DANCE_SECS - MIN_DANCE_SECS)),
        rate = rate,
        rate_syncs_left = RATE_RESYNC_TICKS,
        club_key = ckey,
    }
end

local function start_native_dancer(h: string, spec: NativeDanceSpec, ckey: string): boolean
    local ok = pcall(
        vise.native.call,
        "TASK::TASK_START_SCENARIO_IN_PLACE_HASH",
        "h,u32,i32,b,u32,f32,b->",
        h, spec.hash, -1, true, 0, get_heading(h), false
    )
    if not ok then
        return false
    end
    active_dancers[h] = {
        handle = h,
        kind = "native",
        key = spec.name,
        dance_left = MIN_DANCE_SECS + math.random() * (MAX_DANCE_SECS - MIN_DANCE_SECS),
        rate = 1.0,
        rate_syncs_left = 0,
        club_key = ckey,
    }
    return true
end

local function is_valid_floor_dancer(
    h: string,
    player_ped: string,
    club: any,
    recruiting: boolean
): boolean
    if #h ~= 16 or h == player_ped then
        return false
    end
    if not vise.native.handle_valid(h) then
        return false
    end
    if not ped_flag("PED::IS_PED_HUMAN", h) then
        return false
    end
    if is_dead_or_dying(h)
        or ped_flag("PED::IS_PED_RAGDOLL", h)
        or ped_flag("PED::IS_PED_FLEEING", h)
        or ped_flag("PED::IS_PED_FALLING", h)
        or ped_flag("PED::IS_PED_CLIMBING", h)
        or ped_flag("PED::IS_PED_SWIMMING", h)
        or ped_flag("PED::IS_PED_JUMPING", h)
        or ped_flag("PED::IS_PED_SHOOTING", h)
    then
        return false
    end
    if in_vehicle(h)
        or in_combat(h, player_ped)
        or ped_flag("ENTITY::IS_ENTITY_IN_AIR", h)
        or ped_flag("ENTITY::IS_ENTITY_ATTACHED_TO_ANY_OBJECT", h)
        or ped_flag("ENTITY::IS_ENTITY_ATTACHED_TO_ANY_PED", h)
        or ped_flag("ENTITY::IS_ENTITY_ATTACHED_TO_ANY_VEHICLE", h)
        or ped_flag("PED::IS_PED_RUNNING_MOBILE_PHONE_TASK", h)
        or ped_flag("TASK::IS_PED_RUNNING_TASK_ITEM_INTERACTION", h)
    then
        return false
    end
    if is_blocked_group(h) then
        return false
    end
    if is_tilted(h) then
        return false
    end

    local ok_pos, x, y, z = get_coords(h)
    if not ok_pos then
        return false
    end
    -- Mesmo interior e mesmo salao principal (quando definidos na boate)
    local c_int = tonumber(club.interior_id) or 0
    if c_int > 0 and get_interior(h) ~= c_int then
        return false
    end
    local c_room = tonumber(club.room_key) or 0
    if c_room ~= 0 then
        local pr = get_room_key(h)
        if pr ~= 0 and pr ~= c_room then
            return false
        end
    end
    -- Altura exata do piso da pista (exclui palcos/tablados elevados e mezanino VIP)
    if math.abs(z - club.z) > FLOOR_Z_TOL then
        return false
    end
    -- Raio central da pista (exclui bancos, sofas, bartenders e segurancas da porta)
    local dx, dy = x - club.x, y - club.y
    if (dx * dx + dy * dy) > (FLOOR_RADIUS * FLOOR_RADIUS) then
        return false
    end
    if recruiting then
        if ped_flag("TASK::IS_PED_WALKING", h)
            or ped_flag("TASK::IS_PED_RUNNING", h)
            or ped_flag("TASK::IS_PED_SPRINTING", h)
            or get_speed(h) >= 0.75
        then
            return false
        end
        if not is_standing_upright(h) then
            return false
        end
    end
    return true
end

local function scan_nearby_peds_native(player_ped: string)
    table.clear(pending_peds)
    table.clear(pending_seen)
    local out = buffer.create(16)
    local ok_n = pcall(vise.native.call, "PED::GET_PED_NEARBY_PEDS", "h,buf,i32->i32", player_ped, out, -1)
    if not ok_n then
        return
    end
    local arr = read_u64_addr(out, 0)
    if arr == 0 then
        return
    end
    local head = vise.memory.read(arr, 0x28)
    if head == nil then
        return
    end
    local count = math.min(buffer.readu32(head, 0x08), 32)
    if count <= 0 then
        return
    end
    local refs = vise.memory.read(arr + 0x28, count * 16)
    if refs == nil then
        return
    end
    for i = 0, count - 1 do
        local h = buffer.readstring(refs, i * 16, 16)
        if h ~= player_ped and not pending_seen[h] and vise.native.handle_valid(h) then
            pending_seen[h] = true
            table.insert(pending_peds, h)
        end
    end
end

local function find_active_club(player_ped: string): any?
    local ok_pos, px, py, pz = get_coords(player_ped)
    if not ok_pos then
        return nil
    end
    local cur_int = get_interior(player_ped)
    local cur_room = get_room_key(player_ped)

    local best: any = nil
    local best_d = 999999.0
    for _, c in ipairs(cached_clubs) do
        local c_int = tonumber(c.interior_id) or 0
        local c_room = tonumber(c.room_key) or 0
        local dx, dy, dz = px - c.x, py - c.y, pz - c.z
        local d = math.sqrt(dx * dx + dy * dy + dz * dz)
        local int_ok = (c_int > 0 and cur_int == c_int) or (c_int == 0 and d <= CLUB_ACTIVE_DIST)
        local room_ok = (c_room == 0) or (cur_room == 0) or (cur_room == c_room)
        if int_ok and room_ok and d <= CLUB_ACTIVE_DIST and d < best_d then
            best_d = d
            best = c
        end
    end
    return best
end

vise.events.on("vi_emotes:pose_status", function(msg: any)
    if type(msg) ~= "table" then
        return
    end
    if msg.cmd == "ready" then
        if not pose_ready then
            vise.log("ViceWaves Dancers: conectado ao vi-emotes-pose " .. tostring(msg.version or "?"))
        end
        pose_ready = true
        return
    end
    if not enabled then
        return
    end
    if msg.cmd == "peds" and type(msg.list) == "string" then
        if msg.first == "1" then
            table.clear(pending_peds)
            table.clear(pending_seen)
        end
        for hex in string.gmatch(msg.list, "%x+") do
            if #hex == 32 then
                local h = unhex_handle(hex)
                if not pending_seen[h] then
                    pending_seen[h] = true
                    table.insert(pending_peds, h)
                end
            end
        end
    elseif msg.cmd == "prepared" and type(msg.ped) == "string" and #msg.ped == 32 then
        local h = unhex_handle(msg.ped)
        local entry = active_dancers[h]
        if msg.ok == "1" then
            if entry ~= nil and entry.kind == "pose" and enabled then
                emit_pose_rate(h, entry.rate)
            end
        elseif entry ~= nil and entry.kind == "pose" then
            set_ped_ambient_lock(h, false)
            active_dancers[h] = nil
        end
    elseif msg.cmd == "lost" and type(msg.ped) == "string" and #msg.ped == 32 then
        local h = unhex_handle(msg.ped)
        local entry = active_dancers[h]
        if entry ~= nil and entry.kind == "pose" then
            set_ped_ambient_lock(h, false)
            active_dancers[h] = nil
        end
    elseif msg.cmd == "stale" and type(msg.list) == "string" then
        for hex in string.gmatch(msg.list, "%x+") do
            if #hex == 32 then
                local h = unhex_handle(hex)
                local entry = active_dancers[h]
                if entry ~= nil and entry.kind == "pose" and enabled and vise.native.handle_valid(h) then
                    start_pose_dancer(h, entry.key, entry.rate, entry.club_key, entry.dance_left)
                elseif entry ~= nil and entry.kind == "pose" then
                    set_ped_ambient_lock(h, false)
                    active_dancers[h] = nil
                end
            end
        end
    end
end)

vise.on_tick(function(dt: number)
    local step = if dt > 0 and dt < 0.5 then dt else (1.0 / 60.0)
    elapsed_s += step

    -- Tecla opcional F7 (livre no jogo e nos mods) para ligar/desligar dancadores da pista
    if vise.input.just_pressed("F7") then
        enabled = not enabled
        if not enabled then
            stop_all_dancers("desligado [F7]")
        else
            scan_timer = 0.2
            vise.log("ViceWaves Dancers [F7]: ligado")
        end
    end

    if not enabled then
        return
    end

    if not vise.native.available() then
        return
    end

    -- Handshake silencioso com `vi-emotes-pose.asi` (nao bloqueia as dancas nativas!)
    if not pose_ready and hello_attempts < 20 then
        hello_timer -= step
        if hello_timer <= 0.0 then
            hello_timer = 2.0
            hello_attempts += 1
            pcall(vise.events.emit, "vi_emotes:pose", { cmd = "hello" })
        end
    end

    clubs_refresh_timer -= step
    if clubs_refresh_timer <= 0.0 then
        clubs_refresh_timer = 15.0
        refresh_clubs()
    end

    prune_timer -= step
    if prune_timer <= 0.0 then
        prune_timer = 15.0
        for h, until_t in pairs(rest_until) do
            if elapsed_s >= until_t or not vise.native.handle_valid(h) then
                rest_until[h] = nil
            end
        end
    end

    local ok_p, player_ped = pcall(vise.native.call, "PLAYER::GET_PLAYER_PED", "i32->h", 0)
    if not ok_p or type(player_ped) ~= "string" or #player_ped ~= 16 then
        return
    end

    -- Pausa e solta tudo em cutscene, veiculo ou perseguicao policial
    local ok_cam, cam_ok = pcall(vise.native.call, "CAMERA::IS_GAMEPLAY_CAM_RENDERING", "->b")
    local ok_w, wanted = pcall(vise.native.call, "PLAYER::GET_PLAYER_WANTED_LEVEL", "h->i32", player_ped)
    if (ok_cam and cam_ok == false) or (ok_w and type(wanted) == "number" and wanted > 0) or in_vehicle(player_ped) then
        if active_count() > 0 then
            stop_all_dancers("cena/procurado/veiculo")
        end
        last_club_key = ""
        return
    end

    local club = find_active_club(player_ped)
    if club == nil then
        if active_count() > 0 then
            stop_all_dancers("saiu da pista")
        end
        last_club_key = ""
        return
    end

    local ckey = club_key(club)
    if last_club_key ~= "" and last_club_key ~= ckey then
        stop_all_dancers("trocou de boate")
    end
    last_club_key = ckey

    -- Bloqueio por tick de idles/gestos nos NPCs com pose customizada (evita briga de bracos)
    for h, entry in pairs(active_dancers) do
        if entry.kind == "pose" then
            set_ped_ambient_lock(h, true)
        end
    end

    -- Monitora postura/combate/distancia, reforca `rate` inicial e faz o ciclo humano
    monitor_timer -= step
    if monitor_timer <= 0.0 then
        monitor_timer = MONITOR_INTERVAL
        local to_invalid: { string } = {}
        local to_rest: { string } = {}
        for h, entry in pairs(active_dancers) do
            if not is_valid_floor_dancer(h, player_ped, club, false) then
                table.insert(to_invalid, h)
            else
                if entry.kind == "pose" and entry.rate_syncs_left > 0 then
                    entry.rate_syncs_left -= 1
                    emit_pose_rate(h, entry.rate)
                end
                entry.dance_left -= MONITOR_INTERVAL
                if entry.dance_left <= 0.0 then
                    table.insert(to_rest, h)
                end
            end
        end
        for _, h in ipairs(to_invalid) do
            stop_dancer(h, false)
        end
        for _, h in ipairs(to_rest) do
            stop_dancer(h, true)
        end
    end

    -- Escolhe novos dancadores: maioria nativas mocap GTA VI + ate 3 poses calmas/desaceleradas
    if #pending_peds > 0 and active_count() < MAX_DANCERS then
        local added = 0
        local idx = 1
        while idx <= #pending_peds and active_count() < MAX_DANCERS and added < 2 do
            local h = pending_peds[idx]
            idx += 1
            local resting = rest_until[h] ~= nil and elapsed_s < rest_until[h]
            if active_dancers[h] == nil and not resting and is_valid_floor_dancer(h, player_ped, club, true) then
                rest_until[h] = nil
                local is_male = ped_flag("PED::IS_PED_MALE", h)
                local use_pose = pose_ready
                    and active_pose_count() < MAX_POSE_DANCERS
                    and math.random() < POSE_PICK_CHANCE
                if use_pose then
                    local spec = pick_unique_pose_dance(is_male)
                    local rate = jittered_rate(spec.rate)
                    start_pose_dancer(h, spec.clip, rate, ckey, nil)
                    added += 1
                else
                    local spec = pick_unique_native_dance(is_male)
                    if start_native_dancer(h, spec, ckey) then
                        added += 1
                    end
                end
            end
        end
        if added > 0 then
            vise.log(string.format(
                "ViceWaves Dancers: %d/%d dancando em %s (%d mocap nativas, %d poses lentas)",
                active_count(),
                MAX_DANCERS,
                tostring(club.name),
                active_count() - active_pose_count(),
                active_pose_count()
            ))
        end
        table.clear(pending_peds)
        table.clear(pending_seen)
    end

    -- Scan espacial: usa `vi-emotes-pose.asi` quando conectado, ou fallback nativo sem ele
    scan_timer -= step
    if scan_timer <= 0.0 then
        scan_timer = SCAN_INTERVAL
        if active_count() < MAX_DANCERS then
            if pose_ready then
                pcall(vise.events.emit, "vi_emotes:pose", {
                    cmd = "scan_peds",
                    ped = hex_handle(player_ped),
                    x = string.format("%.2f", club.x),
                    y = string.format("%.2f", club.y),
                    z = string.format("%.2f", club.z),
                    r = string.format("%.1f", SCAN_RADIUS),
                })
            else
                scan_nearby_peds_native(player_ped)
            end
        end
    end
end)

vise.on_unload(function()
    stop_all_dancers("unload")
end)

vise.log("ViceWaves Dancers: desativado por padrao (NPCs originais da balada mantidos; aperte F7 para testar).")
