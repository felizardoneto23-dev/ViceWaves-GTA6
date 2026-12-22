--!strict
-- ViceWaves — NINE1NINE Luzes Nativas 8 zonas (`F8`, AUTO-ON Modo 1 Hora + Momento!)
-- Controla os feixes volumetricos, LEDs e coronas REAIS via `vicewaves_audio.asi` (7 hooks, 8 zonas)
-- SEM luzes artificiais `DRAW_LIGHT_WITH_RANGE` + Teletransporte (`Ctrl+F8`) + Mapeador JSON (`Ctrl+F9`).

local ROT_ORDER_ZYX = 2
local RAY_RANGE = 32.0
local RAY_FLAGS_ALL = 17 -- map geometry (1) + objects (16)
local RAY_FLAGS_OBJ = 16 -- objects only (catches props hidden behind static wall collision)
local NINE1NINE_INTERIOR_ID = 217089

-- AUTO-ON no Modo 1 (AUTO: Hora + Momento + Estacao).
-- F8 alterna: 1 -> 2 -> 3 -> 4 -> 5 -> 6 -> 0 (OFF).
local light_mode = 1
local light_int_timer = 0.0
local cached_interior_id = 0
local cached_hour = -1
local hour_sync_timer = 0.0

local function sync_native_club_light_mode(mode: number)
    if type(vise.events) == "table" and type(vise.events.emit) == "function" then
        local payload: { [string]: any } = { mode = mode }
        if cached_hour >= 0 then
            payload.hour = cached_hour
        end
        pcall(vise.events.emit, "vicewaves:club_lights", payload)
    end
end

local function emit_club_light_map_dump()
    if type(vise.events) == "table" and type(vise.events.emit) == "function" then
        pcall(vise.events.emit, "vicewaves:club_lights", { dump_map = true })
    end
end

local LIGHT_MODE_NAMES = {
    [0] = "OFF (original: luzes + teloes do jogo!)",
    [1] = "AUTO (Diretor: 2 Cores + Tudo Verde/Vermelho/Turquesa!)",
    [2] = "Miku / Anime (Turquesa + Rosa)",
    [3] = "Verde + Azul Gelo (Split Fixo)",
    [4] = "Imersao 1 Cor (Tudo Verde / Vermelho / Turquesa)",
    [5] = "Balada VIP (Safira + Violeta / Ciano + Magenta)",
    [6] = "Baile Funk (Dourado + Carmim)",
}

local function refresh_cached_interior(dt: number)
    light_int_timer -= dt
    if light_int_timer <= 0.0 then
        light_int_timer = 0.5
        local ok_ped, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
        if ok_ped and vise.native.handle_valid(ped) then
            local ok_i, int_id = pcall(vise.native.call, "INTERIOR::GET_INTERIOR_FROM_ENTITY", "h->i32", ped)
            cached_interior_id = if ok_i and type(int_id) == "number" then int_id else 0
        else
            cached_interior_id = 0
        end
    end
end

local function refresh_clock_hour(dt: number)
    hour_sync_timer -= dt
    if hour_sync_timer <= 0.0 then
        hour_sync_timer = 1.0
        local ok_h, h = pcall(vise.native.call, "CLOCK::GET_CLOCK_HOURS", "->i32")
        if ok_h and type(h) == "number" and h >= 0 and h <= 23 and h ~= cached_hour then
            cached_hour = h
            sync_native_club_light_mode(light_mode)
        end
    end
end

local function tick_club_lights(dt: number)
    if type(vise.native) ~= "table" or not vise.native.available() then
        return
    end
    refresh_cached_interior(dt)
    if cached_interior_id ~= NINE1NINE_INTERIOR_ID then
        return
    end
    refresh_clock_hour(dt)
end

local function log_msg(msg: string)
    vise.log("[TELAO_SCAN] " .. msg)
end

local function handle_to_hex(h: any): string
    if type(h) == "number" then
        return string.format("0x%X", h)
    end
    if type(h) ~= "string" or #h == 0 then
        return "nil"
    end
    local parts: { string } = {}
    for i = 1, #h do
        parts[i] = string.format("%02X", string.byte(h, i))
    end
    return "0x" .. table.concat(parts)
end

local function dir_from_euler(rx: number, rz: number): (number, number, number)
    local cos_x = math.cos(rx)
    return -math.sin(rz) * cos_x, math.cos(rz) * cos_x, math.sin(rx)
end

local function probe_ray(ped: string, ox: number, oy: number, oz: number, rx: number, rz: number, tag: string, flags: number): { [string]: any }
    local fx, fy, fz = dir_from_euler(rx, rz)
    local tx = ox + fx * RAY_RANGE
    local ty = oy + fy * RAY_RANGE
    local tz = oz + fz * RAY_RANGE

    local out: { [string]: any } = {
        tag = tag,
        flags = flags,
        ok_probe = false,
        hit = false,
    }

    local ok_p, probe_id = pcall(
        vise.native.call,
        "SHAPETEST::START_EXPENSIVE_SYNCHRONOUS_SHAPE_TEST_LOS_PROBE",
        "v3,v3,i32,h,i32->i32",
        ox, oy, oz,
        tx, ty, tz,
        flags,
        ped,
        4
    )
    if not ok_p or type(probe_id) ~= "number" or probe_id == 0 then
        out.error = tostring(probe_id)
        log_msg(string.format("ray[%s] probe_fail ok=%s res=%s", tag, tostring(ok_p), tostring(probe_id)))
        return out
    end
    out.ok_probe = true
    out.probe_id = probe_id

    if type(buffer) ~= "table" or type(buffer.create) ~= "function" then
        out.error = "buffer API unavailable"
        return out
    end
    local b_hit = buffer.create(8)
    local b_end = buffer.create(32)
    local b_nrm = buffer.create(32)
    local b_ent = buffer.create(24)

    local ok_r, state = pcall(
        vise.native.call,
        "SHAPETEST::GET_SHAPE_TEST_RESULT",
        "i32,buf,buf,buf,buf->i32",
        probe_id, b_hit, b_end, b_nrm, b_ent
    )
    if not ok_r then
        out.error = "get_result_fail: " .. tostring(state)
        log_msg(string.format("ray[%s] get_result_fail: %s", tag, tostring(state)))
        return out
    end

    local hit_i32 = buffer.readi32(b_hit, 0)
    local hx = buffer.readf32(b_end, 0)
    local hy = buffer.readf32(b_end, 4)
    local hz = buffer.readf32(b_end, 8)
    local ent_str = buffer.readstring(b_ent, 0, 16)

    out.state = state
    out.hit = hit_i32 ~= 0
    out.hit_pos = { x = hx, y = hy, z = hz }
    out.ent_hex = handle_to_hex(ent_str)

    if out.hit then
        local valid_ent = vise.native.handle_valid(ent_str)
        out.valid_ent = valid_ent
        if valid_ent then
            local ok_ex, ex = pcall(vise.native.call, "ENTITY::DOES_ENTITY_EXIST", "h->b", ent_str)
            out.exists = ok_ex and ex == true
            if out.exists then
                local ok_m, model_hash = pcall(vise.native.call, "ENTITY::GET_ENTITY_MODEL", "h->u64", ent_str)
                if ok_m then
                    out.model = tostring(model_hash)
                    local ok_rn, rt_num = pcall(vise.native.call, "GRAPHICS::_GET_RENDERTARGET_NUM_OF_MODEL", "u64->u32", model_hash)
                    out.rt_num = if ok_rn then rt_num else nil
                    if ok_rn and type(rt_num) == "number" and rt_num > 0 then
                        local ok_rh, rt_mh = pcall(vise.native.call, "GRAPHICS::_GET_RENDERTARGET_HASH_OF_MODEL", "u64,i32->u32", model_hash, 0)
                        out.model_rt_hash0 = if ok_rh then rt_mh else nil
                    end
                end
                local ok_er, ent_rt_hash = pcall(vise.native.call, "ENTITY::_GET_RENDERTARGET_HASH_OF_ENTITY", "h->u32", ent_str)
                out.entity_rt_hash = if ok_er then ent_rt_hash else nil
                local ok_id, ent_rt_id = pcall(vise.native.call, "HUD::_GET_ENTITY_RENDER_TARGET_ID", "h->i32", ent_str)
                out.entity_rt_id = if ok_id then ent_rt_id else nil
            end
        end
        log_msg(string.format(
            "ray[%s] HIT=(%.2f,%.2f,%.2f) ent=%s valid=%s model=%s rt_num=%s rt_hash=%s rt_id=%s",
            tag, hx, hy, hz, tostring(out.ent_hex), tostring(out.valid_ent),
            tostring(out.model), tostring(out.entity_rt_hash), tostring(out.entity_rt_id), tostring(out.rt_num)
        ))
    else
        log_msg(string.format("ray[%s] MISS state=%s", tag, tostring(state)))
    end

    return out
end

local function run_scan()
    if type(vise.native) ~= "table" or not vise.native.available() then
        log_msg("natives indisponiveis")
        return
    end

    local ok_ped, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
    if not ok_ped or not vise.native.handle_valid(ped) then
        log_msg("player ped invalido")
        return
    end

    local _ok_p, px, py, pz = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", ped, true)
    local _ok_int, interior_id = pcall(vise.native.call, "INTERIOR::GET_INTERIOR_FROM_ENTITY", "h->i32", ped)
    local _ok_rm, room_key = pcall(vise.native.call, "INTERIOR::GET_ROOM_KEY_FROM_ENTITY", "h->u32", ped)
    local ok_c, cx, cy, cz = pcall(vise.native.call, "CAMERA::GET_GAMEPLAY_CAM_COORD", "->v3")
    local ok_rot, rx, ry, rz = pcall(vise.native.call, "CAMERA::GET_GAMEPLAY_CAM_ROT", "i32->v3", ROT_ORDER_ZYX)
    local ok_def_rt, def_rt = true, 0

    local ox = if ok_c and type(cx) == "number" then cx else (px or 0.0)
    local oy = if ok_c and type(cy) == "number" then cy else (py or 0.0)
    local oz = if ok_c and type(cz) == "number" then cz else ((pz or 0.0) + 1.2)
    local base_rx = if ok_rot and type(rx) == "number" then rx else 0.0
    local base_rz = if ok_rot and type(rz) == "number" then rz else 0.0

    local gui_ok = type(vise.gameui) == "table" and vise.gameui.available() == true
    local int_hash_hex = "nil"
    local int_origin = nil
    if type(interior_id) == "number" and interior_id ~= 0 and type(buffer) == "table" and type(buffer.create) == "function" then
        local b_pos = buffer.create(32)
        local b_hash = buffer.create(8)
        local ok_ih = pcall(vise.native.call, "INTERIOR::GET_INTERIOR_LOCATION_AND_NAMEHASH", "i32,buf,buf->", interior_id, b_pos, b_hash)
        if ok_ih then
            local ih = buffer.readu32(b_hash, 0)
            int_hash_hex = string.format("0x%08X", ih)
            int_origin = { x = buffer.readf32(b_pos, 0), y = buffer.readf32(b_pos, 4), z = buffer.readf32(b_pos, 8) }
        end
    end
    local ok_mlc, managed_lights = pcall(vise.native.call, "GRAPHICS::_GET_MANAGED_LIGHT_COUNT", "->u32")
    local ok_mpc, managed_presets = pcall(vise.native.call, "GRAPHICS::_GET_MANAGED_LIGHT_PRESET_COUNT", "->u32")
    log_msg(string.format(
        "START pos=(%.2f,%.2f,%.2f) int=%s int_hash=%s room=%s cam=(%.2f,%.2f,%.2f) rot=(%.3f,%.3f,%.3f) def_rt=%s managed_lights=%s presets=%s gameui=%s",
        px or 0.0, py or 0.0, pz or 0.0,
        tostring(interior_id), int_hash_hex, tostring(room_key),
        ox, oy, oz, base_rx, ry or 0.0, base_rz,
        tostring(if ok_def_rt then def_rt else "err"),
        tostring(if ok_mlc then managed_lights else "err"),
        tostring(if ok_mpc then managed_presets else "err"),
        tostring(gui_ok)
    ))

    local rays = {
        probe_ray(ped, ox, oy, oz, base_rx, base_rz, "center", RAY_FLAGS_ALL),
        probe_ray(ped, ox, oy, oz, base_rx + 0.12, base_rz, "up", RAY_FLAGS_ALL),
        probe_ray(ped, ox, oy, oz, base_rx - 0.12, base_rz, "down", RAY_FLAGS_ALL),
        probe_ray(ped, ox, oy, oz, base_rx, base_rz + 0.12, "left", RAY_FLAGS_ALL),
        probe_ray(ped, ox, oy, oz, base_rx, base_rz - 0.12, "right", RAY_FLAGS_ALL),
        probe_ray(ped, ox, oy, oz, base_rx, base_rz, "obj_center", RAY_FLAGS_OBJ),
        probe_ray(ped, ox, oy, oz, base_rx + 0.12, base_rz, "obj_up", RAY_FLAGS_OBJ),
        probe_ray(ped, ox, oy, oz, base_rx - 0.12, base_rz, "obj_down", RAY_FLAGS_OBJ),
    }

    pcall(vise.storage.set, "last_scan", {
        player = { x = px, y = py, z = pz, interior = interior_id, int_hash = int_hash_hex, int_origin = int_origin, room_key = room_key },
        camera = { x = ox, y = oy, z = oz, rx = base_rx, ry = ry, rz = base_rz },
        def_rt = if ok_def_rt then def_rt else nil,
        managed_lights = if ok_mlc then managed_lights else nil,
        managed_presets = if ok_mpc then managed_presets else nil,
        gameui = gui_ok,
        rays = rays,
    })

    local is_club = interior_id == NINE1NINE_INTERIOR_ID
    if is_club then
        emit_club_light_map_dump()
    end

    if gui_ok then
        local tip = if is_club
            then "Mapeando luzes da NINE1NINE -> scripts/nine1nine_lights_map.json..."
            else "Telao v2 escaneado! Pode voltar pro chat."
        pcall(vise.gameui.notice, "tip", "", tip, nil, 4)
    end
end

local function cycle_club_lights()
    -- Ordem: 1 -> 2 -> 3 -> 4 -> 5 -> 6 -> 0 (OFF) -> 1
    light_mode = (light_mode + 1) % 7
    light_int_timer = 0.0
    sync_native_club_light_mode(light_mode)
    local name = LIGHT_MODE_NAMES[light_mode] or tostring(light_mode)
    vise.log("[CLUB_LIGHTS] mode=" .. tostring(light_mode) .. " " .. name)
    if type(vise.gameui) == "table" and vise.gameui.available() == true then
        pcall(vise.gameui.notice, "tip", "Luzes da Balada [F8]", name, nil, 3)
    end
end

local function teleport_to_nine1nine()
    if type(vise.native) ~= "table" or not vise.native.available() then
        log_msg("natives indisponiveis para teletransporte")
        return
    end
    local ok_ped, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
    if not ok_ped or not vise.native.handle_valid(ped) then
        log_msg("player ped invalido para teletransporte")
        return
    end
    local target_ent = ped
    local ok_in_veh, in_veh = pcall(vise.native.call, "PED::IS_PED_IN_ANY_VEHICLE", "h,b->b", ped, false)
    if ok_in_veh and in_veh == true then
        local ok_veh, veh = pcall(vise.native.call, "PED::GET_VEHICLE_PED_IS_USING", "h,b->h", ped, false)
        if ok_veh and vise.native.handle_valid(veh) then
            target_ent = veh
        end
    end
    local tx, ty, tz = -667.6, 471.5, 3.2
    pcall(vise.native.call, "STREAMING::REQUEST_COLLISION_AT_COORD", "v3->", tx, ty, tz)
    local ok_tp = pcall(
        vise.native.call,
        "ENTITY::SET_ENTITY_COORDS_NO_OFFSET",
        "h,v3,b,b,b,f32->",
        target_ent, tx, ty, tz, false, false, false, 0.0
    )
    if ok_tp then
        log_msg("Teletransportado para Frente NINE1NINE")
        if type(vise.gameui) == "table" and vise.gameui.available() == true then
            pcall(vise.gameui.notice, "tip", "Teletransporte [Ctrl+F8]", "Frente da NINE1NINE!", nil, 3)
        end
    else
        log_msg("falha ao teletransportar para Frente NINE1NINE")
    end
end

vise.on_tick(function(dt)
    if type(vise.input) == "table" and type(vise.input.just_pressed) == "function" then
        -- Ctrl+F9: o F9 sozinho e do medidor de desempenho do VODKA, e abrir o medidor disparava o scan.
        if vise.input.just_pressed("F9") and type(vise.input.is_down) == "function" and vise.input.is_down("CTRL") then
            pcall(run_scan)
        end
        if vise.input.just_pressed("F8") then
            local down_fn = type(vise.input.is_down) == "function"
            if down_fn and vise.input.is_down("CTRL") then
                pcall(teleport_to_nine1nine)
            elseif down_fn and vise.input.is_down("SHIFT") then
                if type(vise.gameui) == "table" and vise.gameui.available() == true then
                    pcall(vise.gameui.notice, "tip", "Holofotes NINE1NINE", "Holofotes nativos agora mudam direto no F8!", nil, 3)
                end
            else
                pcall(cycle_club_lights)
            end
        end
    end
    pcall(tick_club_lights, dt)
end)

vise.on_unload(function(_reason)
    sync_native_club_light_mode(0)
end)

sync_native_club_light_mode(light_mode)
log_msg("Luzes Nativas 8 zonas AUTO-ON Modo 1 (sem luzes artificiais, F8) + TP NINE1NINE (Ctrl+F8) + Mapa JSON (Ctrl+F9) carregados")
