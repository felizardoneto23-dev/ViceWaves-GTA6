-- ViceWaves Club Dancers (`scripts/vicewaves_club_dancers.luau`)
-- Anima NPCs individuais na pista das boates usando o motor `vi-emotes-pose.asi`
-- (VI-Emotes v1.2.1), SEM tocar nenhuma musica embutida dos emotes — apenas o som
-- real da balada do ViceWaves (Club PA v2)!
--
-- Curadoria exata do usuario: 48 dancas escolhidas (zero dancas fora da lista!),
-- separadas por genero via `PED::IS_PED_MALE` (13 femininas, 15 masculinas, 20 unissex)
-- e com calibracao individual de velocidade para o ritmo natural da balada:
--   * Desaceleradas (0.72 - 0.82): passos originalmente freneticos/rapidos
--   * Ritmo medio   (0.84 - 0.90): groove firme de pista
--   * Natural/R&B   (0.92 - 0.94): hip-hop e balanco suave
--
-- Humanizacao:
--   * Regra 25%/75%: ate 8 NPCs em destaque enquanto o resto segue o balanco nativo
--   * Ciclo "Danca -> Descansa -> Outro entra": 28-55s dancando, depois 18-38s de pausa
--   * Micro-variacao organica de velocidade (±0.04, clamp 0.68..1.05) e zero repeticao simultanea
--
-- Filtros inteligentes (so "pessoas certas" na pista):
--   * Mesmo interior e mesmo salao principal (`room_key`) da boate
--   * Altura exata do piso da pista (`|z - club.z| <= 0.70m`) -> pula tablados/palcos elevados
--   * Raio central da pista (`<= 13.5m`) -> pula segurancas da porta, bartenders e VIPs/mesas
--   * Pula grupos PROSTITUTE, COP, SECURITY_GUARD e PRIVATE_SECURITY
--   * Pula mortos, ragdoll, fugindo, combate, em veiculo ou correndo/andando rapido
--   * Pula jogador e pausa/solta tudo em cutscenes, procurado, ao sair da boate ou unload
--
-- Tecla opcional:
--   F7 -> Liga/desliga os dancadores individuais na pista

--!strict

local MAX_DANCERS = 8
local SCAN_INTERVAL = 2.5
local MONITOR_INTERVAL = 0.5
local FLOOR_Z_TOL = 0.70
local FLOOR_RADIUS = 13.5
local CLUB_ACTIVE_DIST = 26.0
local MIN_DANCE_SECS = 28.0
local MAX_DANCE_SECS = 55.0
local MIN_REST_SECS = 18.0
local MAX_REST_SECS = 38.0
local SCAN_RADIUS = 16.0
local RATE_JITTER = 0.04
local RATE_MIN = 0.68
local RATE_MAX = 1.05

type DanceSpec = {
    clip: string,
    rate: number,
    gender: string, -- "F" (mulheres), "M" (homens), "U" (ambos)
}

-- Lista exata das 48 dancas escolhidas pelo usuario (nada fora dela entra!).
-- Genero: 13 "F" (so mulheres), 15 "M" (so homens), 20 "U" (unissex).
local DANCE_POOL: { DanceSpec } = {
    -- Desaceleradas (0.72 - 0.82): eram rapidas/freneticas demais
    { clip = "breakneck", rate = 0.72, gender = "M" },
    { clip = "squatkick", rate = 0.74, gender = "M" },
    { clip = "skastraterrestrial", rate = 0.75, gender = "U" },
    { clip = "electroshuffle", rate = 0.76, gender = "U" },
    { clip = "springy", rate = 0.76, gender = "U" },
    { clip = "nitrofueled", rate = 0.76, gender = "U" },
    { clip = "mikumikubeam", rate = 0.76, gender = "F" },
    { clip = "jumparound", rate = 0.78, gender = "M" },
    { clip = "gangnamstyle", rate = 0.78, gender = "M" },
    { clip = "shootdance", rate = 0.78, gender = "M" },
    { clip = "jabbaswitchway", rate = 0.78, gender = "M" },
    { clip = "discosurfcurse", rate = 0.78, gender = "U" },
    { clip = "getoutofyourmind", rate = 0.78, gender = "F" },
    { clip = "firework", rate = 0.80, gender = "U" },
    { clip = "therobot", rate = 0.80, gender = "M" },
    { clip = "swolecat", rate = 0.80, gender = "M" },
    { clip = "aroundtheworld", rate = 0.80, gender = "U" },
    { clip = "byebyebye", rate = 0.82, gender = "U" },
    { clip = "6foot7foot", rate = 0.82, gender = "M" },
    { clip = "redred", rate = 0.82, gender = "U" },

    -- Ritmo medio calibrado (0.84 - 0.90): groove firme de pista
    { clip = "groovejam", rate = 0.84, gender = "U" },
    { clip = "discofever", rate = 0.85, gender = "U" },
    { clip = "getgriddy", rate = 0.85, gender = "M" },
    { clip = "scenario", rate = 0.85, gender = "U" },
    { clip = "swipeit", rate = 0.85, gender = "U" },
    { clip = "fiestaflame", rate = 0.85, gender = "F" },
    { clip = "bigguy", rate = 0.86, gender = "M" },
    { clip = "itsme", rate = 0.86, gender = "U" },
    { clip = "themacarena", rate = 0.86, gender = "F" },
    { clip = "nevergonna", rate = 0.86, gender = "U" },
    { clip = "hangloosecelebration", rate = 0.86, gender = "U" },
    { clip = "youreawinner", rate = 0.86, gender = "M" },
    { clip = "laidbackshuffle", rate = 0.88, gender = "U" },
    { clip = "smoothmoves", rate = 0.88, gender = "U" },
    { clip = "popularvibe", rate = 0.88, gender = "F" },
    { clip = "pointandstrut", rate = 0.88, gender = "F" },
    { clip = "socialclimber", rate = 0.88, gender = "F" },
    { clip = "everybodylovesme", rate = 0.88, gender = "U" },
    { clip = "trueheart", rate = 0.88, gender = "F" },
    { clip = "walkinpretty", rate = 0.90, gender = "F" },

    -- Groove natural / Hip-Hop & R&B (0.92 - 0.94)
    { clip = "snoopswalk", rate = 0.92, gender = "M" },
    { clip = "hotlinebling", rate = 0.92, gender = "M" },
    { clip = "realslimshady", rate = 0.92, gender = "M" },
    { clip = "vibin", rate = 0.92, gender = "U" },
    { clip = "hipsdontlie", rate = 0.92, gender = "F" },
    { clip = "midnightsun", rate = 0.94, gender = "F" },
    { clip = "luxefit", rate = 0.94, gender = "F" },
    { clip = "stuck", rate = 0.94, gender = "F" },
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
    clip: string,
    dance_left: number,
    rate: number,
    club_key: string,
}

local enabled = true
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

local function stop_dancer(h: string, send_to_rest: boolean)
    if active_dancers[h] ~= nil then
        active_dancers[h] = nil
        if send_to_rest then
            rest_until[h] = elapsed_s + MIN_REST_SECS + math.random() * (MAX_REST_SECS - MIN_REST_SECS)
        end
        if #h == 16 then
            pcall(vise.events.emit, "vi_emotes:pose", { cmd = "stop", ped = hex_handle(h) })
        end
    end
end

local function stop_all_dancers(reason: string?)
    local count = 0
    for h, _ in pairs(active_dancers) do
        count += 1
        if #h == 16 then
            pcall(vise.events.emit, "vi_emotes:pose", { cmd = "stop", ped = hex_handle(h) })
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

local function pick_unique_dance(is_male: boolean, avoid_clip: string?): DanceSpec
    local used: { [string]: boolean } = {}
    for _, entry in pairs(active_dancers) do
        used[entry.clip] = true
    end
    if avoid_clip ~= nil then
        used[avoid_clip] = true
    end

    local compatible: { DanceSpec } = {}
    local choices: { DanceSpec } = {}
    for _, spec in ipairs(DANCE_POOL) do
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
local function start_dancer(h: string, clip: string, rate: number, ckey: string, keep_duration: number?)
    local hex = hex_handle(h)
    pcall(vise.events.emit, "vi_emotes:pose", {
        cmd = "play",
        clip = clip,
        ped = hex,
        loop = "1",
        sync = "1",
        player = "0",
        keep_phase = "0",
    })
    pcall(vise.events.emit, "vi_emotes:pose", {
        cmd = "rate",
        ped = hex,
        rate = string.format("%.2f", rate),
    })
    active_dancers[h] = {
        handle = h,
        clip = clip,
        dance_left = keep_duration or (MIN_DANCE_SECS + math.random() * (MAX_DANCE_SECS - MIN_DANCE_SECS)),
        rate = rate,
        club_key = ckey,
    }
end

local function is_valid_floor_dancer(
    h: string,
    player_ped: string,
    club: any,
    require_calm_speed: boolean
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
    if is_dead_or_dying(h) or ped_flag("PED::IS_PED_RAGDOLL", h) or ped_flag("PED::IS_PED_FLEEING", h) then
        return false
    end
    if in_vehicle(h) or in_combat(h, player_ped) then
        return false
    end
    if is_blocked_group(h) then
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
    -- Altura do piso da pista (exclui palcos/tablados elevados e mezanino VIP)
    if math.abs(z - club.z) > FLOOR_Z_TOL then
        return false
    end
    -- Raio central da pista (exclui segurancas da porta, bartenders e mesas laterais)
    local dx, dy = x - club.x, y - club.y
    if (dx * dx + dy * dy) > (FLOOR_RADIUS * FLOOR_RADIUS) then
        return false
    end
    if require_calm_speed and get_speed(h) >= 0.75 then
        return false
    end
    return true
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
    elseif msg.cmd == "peds" and type(msg.list) == "string" then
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
    elseif (msg.cmd == "lost" or (msg.cmd == "prepared" and msg.ok == "0")) and type(msg.ped) == "string" and #msg.ped == 32 then
        local h = unhex_handle(msg.ped)
        if active_dancers[h] ~= nil then
            active_dancers[h] = nil
        end
    elseif msg.cmd == "stale" and type(msg.list) == "string" then
        for hex in string.gmatch(msg.list, "%x+") do
            if #hex == 32 then
                local h = unhex_handle(hex)
                local entry = active_dancers[h]
                if entry ~= nil and enabled and vise.native.handle_valid(h) then
                    start_dancer(h, entry.clip, entry.rate, entry.club_key, entry.dance_left)
                else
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

    if not vise.native.available() then
        return
    end

    -- Handshake silencioso com `vi-emotes-pose.asi`
    if not pose_ready and hello_attempts < 20 then
        hello_timer -= step
        if hello_timer <= 0.0 then
            hello_timer = 2.0
            hello_attempts += 1
            pcall(vise.events.emit, "vi_emotes:pose", { cmd = "hello" })
        end
        return
    end

    if not enabled or not pose_ready then
        return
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

    -- Monitora saude/combate/distancia e faz o ciclo humano "Danca (28-55s) -> Descansa (18-38s)"
    monitor_timer -= step
    if monitor_timer <= 0.0 then
        monitor_timer = MONITOR_INTERVAL
        local to_invalid: { string } = {}
        local to_rest: { string } = {}
        for h, entry in pairs(active_dancers) do
            if not is_valid_floor_dancer(h, player_ped, club, false) then
                table.insert(to_invalid, h)
            else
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

    -- Escolhe novos dancadores (ignorando quem esta descansando no balanco nativo)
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
                local spec = pick_unique_dance(is_male, nil)
                local rate = jittered_rate(spec.rate)
                start_dancer(h, spec.clip, rate, ckey, nil)
                added += 1
            end
        end
        if added > 0 then
            vise.log(string.format("ViceWaves Dancers: %d/%d dancando na pista de %s (48 curadas, sem musica do emote)", active_count(), MAX_DANCERS, tostring(club.name)))
        end
        table.clear(pending_peds)
        table.clear(pending_seen)
    end

    -- Pede novo scan espacial ao `vi-emotes-pose.asi`
    scan_timer -= step
    if scan_timer <= 0.0 then
        scan_timer = SCAN_INTERVAL
        if active_count() < MAX_DANCERS then
            pcall(vise.events.emit, "vi_emotes:pose", {
                cmd = "scan_peds",
                ped = hex_handle(player_ped),
                x = string.format("%.2f", club.x),
                y = string.format("%.2f", club.y),
                z = string.format("%.2f", club.z),
                r = string.format("%.1f", SCAN_RADIUS),
            })
        end
    end
end)

vise.on_unload(function()
    stop_all_dancers("unload")
end)

vise.log("ViceWaves Dancers carregado! 48 dancas curadas por genero e desaceleradas, sem musica de emote (F7 = ligar/desligar).")
