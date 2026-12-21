--!strict
-- ViceWaves — NINE1NINE Luzes RGB Beat-Synced 9 zonas (`F8`, AUTO-ON no Modo 1!)
-- + Holofotes Gerenciados no Teto (`Shift+F8`, experimental)
-- + Teletransporte (`Ctrl+F8`) + Screen Scanner (`F9`).
--
-- Sincronizacao real: escuta `vicewaves:beat` emitido a ~30 Hz pelo `vicewaves_audio.asi`.
-- Quando nao houver evento recente (ex.: musica pausada ou .asi antigo), usa um pulso
-- ritmico de 126 BPM suave para que as cores continuem visivelmente vivas ao entrar.

local ROT_ORDER_ZYX = 2
local RAY_RANGE = 32.0
local RAY_FLAGS_ALL = 17 -- map geometry (1) + objects (16)
local RAY_FLAGS_OBJ = 16 -- objects only (catches props hidden behind static wall collision)
local NINE1NINE_INTERIOR_ID = 217089

-- AUTO-ON no Modo 1 (Miku / Anime) assim que entrar na NINE1NINE.
-- F8 alterna: 1 -> 2 -> 3 -> 4 -> 0 (OFF).
local light_mode = 1
local light_t = 0.0
local light_int_timer = 0.0
local cached_interior_id = 0

-- Telemetria real de grave/batida (vicewaves:beat)
local audio_bass = 0.0
local audio_air = 0.0
local audio_beat = 0.0
local audio_last_t = -99.0
local audio_sync_logged = false
local beat_step = 0
local beat_cooldown = 0.0
local fallback_beat_acc = 0.0

-- Teste experimental: 2 holofotes nativos gerenciados no teto (`Shift+F8`)
local spots_active = false
local spot_ids: { number } = {}
local spot_script_lights_on = false
local SPOT_POSITIONS = {
    { x = -682.5, y = 496.0, z = 9.2 },
    { x = -678.5, y = 496.0, z = 9.2 },
}

local LIGHT_MODE_NAMES = {
    [0] = "OFF (original)",
    [1] = "Miku / Anime (Turquesa + Rosa + Ciano + Violeta, no grave!)",
    [2] = "Balada VIP Neon (Azul + Roxo + Aqua, no grave!)",
    [3] = "Baile Funk (Dourado + Verde Neon + Magenta, no grave!)",
    [4] = "RGB Disco (ciclo vivo nas 9 zonas!)",
}

local MIKU_PALETTE = {
    { 0, 255, 213 },   -- Turquesa Miku
    { 255, 20, 147 },  -- Rosa Choque
    { 0, 200, 255 },   -- Ciano Eletrico
    { 157, 43, 255 },  -- Violeta Neon
}

local VIP_PALETTE = {
    { 20, 120, 255 },  -- Azul Eletrico
    { 170, 35, 255 },  -- Roxo Real
    { 0, 255, 220 },   -- Aqua Neon
}

local FUNK_PALETTE = {
    { 255, 195, 20 },  -- Dourado
    { 30, 255, 110 },  -- Verde Neon
    { 255, 30, 140 },  -- Magenta Quente
}

local function lerp_rgb(r0: number, g0: number, b0: number, r1: number, g1: number, b1: number, t: number): (number, number, number)
    local u = math.max(0.0, math.min(1.0, t))
    return math.floor(r0 + (r1 - r0) * u + 0.5),
        math.floor(g0 + (g1 - g0) * u + 0.5),
        math.floor(b0 + (b1 - b0) * u + 0.5)
end

local function hsv_to_rgb(h: number, s: number, v: number): (number, number, number)
    local hh = (h % 1.0) * 6.0
    local i = math.floor(hh)
    local f = hh - i
    local p = v * (1.0 - s)
    local q = v * (1.0 - f * s)
    local t = v * (1.0 - (1.0 - f) * s)
    local r, g, b = v, p, q
    if i == 0 then
        r, g, b = v, t, p
    elseif i == 1 then
        r, g, b = q, v, p
    elseif i == 2 then
        r, g, b = p, v, t
    elseif i == 3 then
        r, g, b = p, q, v
    elseif i == 4 then
        r, g, b = t, p, v
    end
    return math.floor(r * 255 + 0.5), math.floor(g * 255 + 0.5), math.floor(b * 255 + 0.5)
end

local function pal_color(pal: { { number } }, idx: number): (number, number, number)
    local c = pal[((idx - 1) % #pal) + 1]
    return c[1], c[2], c[3]
end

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

local function draw_club_light(x: number, y: number, z: number, r: number, g: number, b: number, range: number, intensity: number)
    pcall(
        vise.native.call,
        "GRAPHICS::DRAW_LIGHT_WITH_RANGE",
        "v3,i32,i32,i32,f32,f32->",
        x, y, z, r, g, b, range, intensity
    )
end

local function update_beat_state(dt: number): (number, number, number, boolean)
    light_t += dt
    if beat_cooldown > 0.0 then
        beat_cooldown -= dt
    end

    local has_real_audio = (light_t - audio_last_t) < 1.5
    local bass = 0.0
    local air = 0.0
    local kick = 0.0

    if has_real_audio then
        bass = audio_bass
        air = audio_air
        kick = audio_beat
        if kick > 0.52 and beat_cooldown <= 0.0 then
            beat_step += 1
            beat_cooldown = 0.26
        end
    else
        -- Fallback ritmico 126 BPM (~2.1 batidas/s) enquanto nao chegar evento `vicewaves:beat`.
        local beat_hz = 2.1
        fallback_beat_acc += dt * beat_hz
        local frac = fallback_beat_acc % 1.0
        if fallback_beat_acc >= 1.0 then
            fallback_beat_acc -= math.floor(fallback_beat_acc)
            beat_step += 1
        end
        kick = math.exp(-frac * 4.8)
        bass = 0.42 + 0.58 * kick
        air = 0.5 + 0.5 * math.sin(light_t * 5.2)
    end

    return bass, air, kick, has_real_audio
end

local function zone_colors(mode: number, step: number, t: number): { { number } }
    local out: { { number } } = {}
    if mode == 1 then
        for z = 1, 9 do
            local r, g, b = pal_color(MIKU_PALETTE, step + z)
            out[z] = { r, g, b }
        end
    elseif mode == 2 then
        for z = 1, 9 do
            local r, g, b = pal_color(VIP_PALETTE, step + z)
            out[z] = { r, g, b }
        end
    elseif mode == 3 then
        for z = 1, 9 do
            local r, g, b = pal_color(FUNK_PALETTE, step + z)
            out[z] = { r, g, b }
        end
    else
        local base_h = t * 0.28 + (step % 8) * 0.08
        for z = 1, 9 do
            local r, g, b = hsv_to_rgb(base_h + (z - 1) * 0.11, 1.0, 1.0)
            out[z] = { r, g, b }
        end
    end
    return out
end

local function tick_club_lights(dt: number)
    if light_mode == 0 and not spots_active then
        return
    end
    if type(vise.native) ~= "table" or not vise.native.available() then
        return
    end
    refresh_cached_interior(dt)
    if cached_interior_id ~= NINE1NINE_INTERIOR_ID then
        return
    end

    local bass, air, kick, _real = update_beat_state(dt)
    local cols = zone_colors(if light_mode == 0 then 1 else light_mode, beat_step, light_t)

    if light_mode > 0 then
        local sweep = light_t * (1.1 + bass * 1.1)
        local stage_int = 11.0 + 18.0 * bass + 12.0 * kick   -- palco/pista/teto (bem vivo!)
        local truss_int = 10.0 + 14.0 * air + 10.0 * kick    -- trelicas/paredes superiores
        local vip_int = 4.5 + 5.5 * bass + 3.5 * kick        -- sofas VIP / frente DJ (sem estourar rosto)
        local mez_int = 9.0 + 12.0 * bass + 8.0 * kick       -- escada / mezanino

        -- 1. Palco / DJ superior
        draw_club_light(-680.5, 505.0, 6.8, cols[1][1], cols[1][2], cols[1][3], 22.0, stage_int)
        -- 2. Frente da cabine DJ
        draw_club_light(-680.5, 501.2, 3.6, cols[2][1], cols[2][2], cols[2][3], 12.0, vip_int)
        -- 3. Pista esquerda (varrendo no ritmo)
        draw_club_light(
            -683.0 + math.sin(sweep) * 3.4,
            495.5 + math.cos(sweep * 0.85) * 3.0,
            6.2,
            cols[3][1], cols[3][2], cols[3][3], 20.0, stage_int
        )
        -- 4. Pista direita (varrendo no ritmo)
        draw_club_light(
            -677.5 + math.cos(sweep * 0.92) * 3.4,
            495.5 + math.sin(sweep * 0.88) * 3.0,
            6.2,
            cols[4][1], cols[4][2], cols[4][3], 20.0, stage_int
        )
        -- 5. Sofas VIP direita
        draw_club_light(-672.5, 499.0, 4.9, cols[5][1], cols[5][2], cols[5][3], 12.0, vip_int)
        -- 6. Sofas VIP esquerda
        draw_club_light(-688.0, 499.0, 4.9, cols[6][1], cols[6][2], cols[6][3], 12.0, vip_int)
        -- 7. Escada / mezanino
        draw_club_light(-674.0, 491.0, 7.2, cols[7][1], cols[7][2], cols[7][3], 19.0, mez_int)
        -- 8. Trelica teto esquerda (lavagem aerea forte)
        draw_club_light(-685.5, 498.5, 8.6, cols[8][1], cols[8][2], cols[8][3], 21.0, truss_int)
        -- 9. Trelica teto direita (lavagem aerea forte)
        draw_club_light(-675.0, 498.5, 8.6, cols[9][1], cols[9][2], cols[9][3], 21.0, truss_int)
    end

    -- Atualiza cores dos holofotes nativos gerenciados (quando ligados via Shift+F8).
    if spots_active and #spot_ids > 0 then
        local sp_int = 22.0 + 30.0 * bass + 24.0 * kick
        for i, id in ipairs(spot_ids) do
            local c = cols[((i - 1) % #cols) + 1]
            pcall(vise.native.call, "GRAPHICS::_SET_LIGHT_COLOUR", "i32,i32,i32,i32->", id, c[1], c[2], c[3])
            pcall(vise.native.call, "GRAPHICS::_SET_LIGHT_INTENSITY", "i32,f32->", id, sp_int)
        end
    end
end

local function cleanup_managed_spots(reason: string)
    if type(vise.native) == "table" and vise.native.available() then
        for _, id in ipairs(spot_ids) do
            pcall(vise.native.call, "GRAPHICS::_SET_LIGHT_VISIBLE", "i32,b->", id, false)
            pcall(vise.native.call, "GRAPHICS::_REMOVE_POSITIONED_LIGHT", "i32->u32", id)
        end
        if spot_script_lights_on then
            pcall(vise.native.call, "GRAPHICS::_DEACTIVATE_SCRIPT_LIGHTS", "->")
            spot_script_lights_on = false
        end
    end
    if #spot_ids > 0 then
        vise.log(string.format("[CLUB_SPOTS] removidos %d holofotes gerenciados (%s)", #spot_ids, reason))
    end
    table.clear(spot_ids)
    spots_active = false
end

local function toggle_managed_spots()
    if type(vise.native) ~= "table" or not vise.native.available() then
        return
    end
    if spots_active then
        cleanup_managed_spots("Shift+F8 OFF")
        if type(vise.gameui) == "table" and vise.gameui.available() == true then
            pcall(vise.gameui.notice, "tip", "Holofotes Teto [Shift+F8]", "Desligado — holofotes removidos", nil, 3)
        end
        return
    end

    spots_active = true
    table.clear(spot_ids)
    local ok_act, res_act = pcall(vise.native.call, "GRAPHICS::_ACTIVATE_SCRIPT_LIGHTS", "->")
    spot_script_lights_on = ok_act
    vise.log(string.format("[CLUB_SPOTS] ACTIVATE_SCRIPT_LIGHTS ok=%s res=%s", tostring(ok_act), tostring(res_act)))

    for i, pos in ipairs(SPOT_POSITIONS) do
        local ok_add, id = pcall(vise.native.call, "GRAPHICS::_ADD_MANAGED_LIGHT", "->u32")
        if ok_add and type(id) == "number" then
            local ok_t = pcall(vise.native.call, "GRAPHICS::_SET_LIGHT_TYPE", "i32,i32->", id, 1)
            local ok_p = pcall(vise.native.call, "GRAPHICS::_SET_LIGHT_POSITION", "i32,v3->", id, pos.x, pos.y, pos.z)
            local ok_d = pcall(vise.native.call, "GRAPHICS::_SET_LIGHT_DIRECTION", "i32,v3->", id, 0.0, 0.0, -1.0)
            local ok_c = pcall(vise.native.call, "GRAPHICS::_SET_LIGHT_COLOUR", "i32,i32,i32,i32->", id, 0, 255, 213)
            local ok_i = pcall(vise.native.call, "GRAPHICS::_SET_LIGHT_INTENSITY", "i32,f32->", id, 35.0)
            local ok_v = pcall(vise.native.call, "GRAPHICS::_SET_LIGHT_VISIBLE", "i32,b->", id, true)
            table.insert(spot_ids, id)
            vise.log(string.format(
                "[CLUB_SPOTS] spot[%d] id=%d pos=(%.1f,%.1f,%.1f) type=%s pos_ok=%s dir=%s col=%s int=%s vis=%s",
                i, id, pos.x, pos.y, pos.z,
                tostring(ok_t), tostring(ok_p), tostring(ok_d), tostring(ok_c), tostring(ok_i), tostring(ok_v)
            ))
        else
            vise.log(string.format("[CLUB_SPOTS] spot[%d] ADD_MANAGED_LIGHT falhou ok=%s res=%s", i, tostring(ok_add), tostring(id)))
        end
    end

    if type(vise.gameui) == "table" and vise.gameui.available() == true then
        pcall(
            vise.gameui.notice,
            "tip",
            "Holofotes Teto [Shift+F8]",
            string.format("%d holofotes gerenciados ligados!", #spot_ids),
            nil,
            3
        )
    end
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

    if gui_ok then
        pcall(vise.gameui.notice, "tip", "", "Telao v2 escaneado! Pode voltar pro chat.", nil, 4)
    end
end

local function cycle_club_lights()
    -- Ordem: 1 -> 2 -> 3 -> 4 -> 0 (OFF) -> 1
    light_mode = (light_mode + 1) % 5
    light_int_timer = 0.0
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

-- Inscricao defensiva no evento de batida real emitido por `vicewaves_audio.asi`.
if type(vise.events) == "table" and type(vise.events.on) == "function" then
    vise.events.on("vicewaves:beat", function(payload: any)
        local b: number? = nil
        local a: number? = nil
        local k: number? = nil
        if type(payload) == "table" then
            b = tonumber(payload.bass)
            a = tonumber(payload.air)
            k = tonumber(payload.beat)
        elseif type(payload) == "string" then
            b = tonumber(string.match(payload, '"bass"%s*:%s*([%d%.%-]+)'))
            a = tonumber(string.match(payload, '"air"%s*:%s*([%d%.%-]+)'))
            k = tonumber(string.match(payload, '"beat"%s*:%s*([%d%.%-]+)'))
        end
        if b ~= nil or a ~= nil or k ~= nil then
            audio_bass = math.clamp(b or 0.0, 0.0, 1.0)
            audio_air = math.clamp(a or 0.0, 0.0, 1.0)
            audio_beat = math.clamp(k or 0.0, 0.0, 1.0)
            audio_last_t = light_t
            if not audio_sync_logged then
                audio_sync_logged = true
                vise.log("[CLUB_LIGHTS] sincronizado com batida real do audio (vicewaves:beat)")
            end
        end
    end)
end

vise.on_tick(function(dt)
    if type(vise.input) == "table" and type(vise.input.just_pressed) == "function" then
        if vise.input.just_pressed("F9") then
            pcall(run_scan)
        end
        if vise.input.just_pressed("F8") then
            local down_fn = type(vise.input.is_down) == "function"
            if down_fn and vise.input.is_down("CTRL") then
                pcall(teleport_to_nine1nine)
            elseif down_fn and vise.input.is_down("SHIFT") then
                pcall(toggle_managed_spots)
            else
                pcall(cycle_club_lights)
            end
        end
    end
    if light_mode > 0 or spots_active then
        pcall(tick_club_lights, dt)
    end
end)

vise.on_unload(function(_reason)
    if spots_active or #spot_ids > 0 then
        cleanup_managed_spots("unload")
    end
end)

log_msg("Luzes RGB 9 zonas AUTO-ON Modo 1 Miku (F8) + Holofotes Teto (Shift+F8) + TP NINE1NINE (Ctrl+F8) + Scanner (F9) carregados")
