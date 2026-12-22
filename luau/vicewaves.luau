--!strict
-- ViceWaves — Multi-Station Custom Radio & Podcast Grid for GTA VI (VISE v0.4.0+)
--
-- Features:
--   * Unlimited custom stations & podcasts: 1 folder inside `scripts/vicewaves_stations/` = 1 tile.
--   * Studio-grade anti-aliased Poppins TrueType typography & square cover art rendered on a
--     background thread in `plugins/vicewaves_audio.asi` and streamed via VISE's lock-free
--     `vise.ui.canvas_*` API (100% safe with DLSS Frame Generation & HDR — zero DX12 stalls).
--   * Radio mode (continuous / shuffle + optional DJ voice clips in `vinhetas/` subfolder)
--     and Podcast mode (remembers exact playback position per station across sessions).
--   * Native GTA VI integration: detects vehicle entry/exit, mutes native car radio while playing,
--     supports Car-Only mode vs Headphones (Always) mode, and ducks volume on pause.
--
-- Controls (zero conflict with VODKA driving/menu keys or VISE Insert overlay):
--   F3  or  LB + D-Pad Up   Toggle ViceWaves tile grid
--   F2                      Quick Play / Pause (when a station is active)
--   PageUp / PageDown       Quick Next / Previous track (when a station is active)
--   Inside grid:
--     Arrow Keys / D-Pad    Navigate tiles
--     Enter / A (Cross)     Play selected station (or pause/resume if already active)
--     F2 / Y (Triangle)     Play / Pause
--     Delete / X (Square)   Stop playback (returns to GTA VI native radio)
--     PgDn / PgUp or LB/RB  Previous / Next track
--     Home / End            Seek -15s / +15s (great for podcasts)
--     - / +  or  LT / RT    Volume down / up
--     F12                   Toggle Car-Only vs Always (Headphones)
--     F11                   Rescan station folders live
--     M                     Boate em missao: som original do jogo (padrao) ou estacoes do mod
--     K                     Clima Dinamico: chuva, temporal de fim de tarde, neblina, furacao raro (fora de missao)
--     Q                     Roda do carro: so as 4 escolhidas (1-4) -> todas do mod -> so as originais do jogo
--     Backspace / F3 / B    Close grid

local VehicleHelpers = require("vehicle_helpers")

type StationSummary = {
    id: string,
    name: string,
    subtitle: string,
    category: string,
    club: boolean,
    wheel: boolean?,
    mode: string,
    accent: string,
    cover_slot: number?,
    tile_gen: number,
    is_live: boolean,
    track_count: number,
    vinheta_count: number,
    saved_track: number,
    saved_pos: number,
}

type ClubScheduleSlot = {
    start_hour: number?,
    end_hour: number?,
    days: { any }?,
    station_id: string,
}

type ClubRotationBlock = {
    station_id: string,
    mins: number,
}

type SavedClubZone = {
    name: string?,
    interior_id: number,
    room_key: number?,
    x: number,
    y: number,
    z: number,
    station_id: string,
    station_name: string,
    range: number?,
    door_range: number?,
    reverb: number?,
    entry_trigger: string?,
    entry_track: string?,
    entry_start_secs: number?,
    mission_script: string?,
    mission_entry_track: string?,
    mission_entry_start_secs: number?,
    mission_station_id: string?,
    schedule: { ClubScheduleSlot }?,
    rotation: { ClubRotationBlock }?,
}

type PortableEmitter = {
    x: number,
    y: number,
    z: number,
    interior_id: number,
    station_id: string,
    from_native_selector: boolean,
}

type PlaybackState = {
    connected: boolean,
    active_station: string?,
    active_name: string?,
    active_mode: string?,
    active_accent: string?,
    active_cover_slot: number?,
    header_gen: number,
    footer_gen: number,
    toast_gen: number,
    ui_scale: number,
    modal_gen: number,
    playing: boolean,
    paused: boolean,
    auto_paused: boolean,
    is_vinheta: boolean,
    mission_active: boolean,
    clubs_gen: number,
    track_title: string,
    track_artist: string,
    obs_hex: string,
    obs_station_hash: number,
    obs_seq: number,
    we_id: string,
    we_hash: number,
    we_x: number,
    we_y: number,
    we_z: number,
    we_vol: number,
    we_indoor: boolean,
    we_seq: number,
    we_owned: boolean,
    track_index: number,
    track_count: number,
    elapsed: number,
    duration: number,
    volume: number,
    duck: number,
    stations_dir: string,
    error: string?,
    wheel_mode: string,
    stations: { StationSummary },
}

type CanvasSlot = {
    id: number,
    gen: number,
    w: number,
    h: number,
    station_id: string?,
}

type WheelSlotBinding = {
    slot: number,
    wheel_pos: number,
    station_id: string,
    station_name: string,
    stock_hash: number,
    stock_name: string?,
    vise_id: number,
    pic_key: string?,
}

-- F3 B2: uma fileira so de radios, 6 por vez, rolando para os lados.
local GRID_COLS = 6
local MAX_VISIBLE_ROWS = 1
-- VISE aceita ate 16 estacoes nossas na roda nativa (docs/ui/radio.md): cada uma toma o lugar
-- de uma radio original, da vaga 20 (WKTT) descendo, sempre vizinhas.
-- Vagas da roda que o ViceWaves usa, em ordem. 20..17: o VISE troca a radio na tabela do jogo
-- (station_add). Abaixo de 17 essa troca derruba o jogo (testado: vaga 16 = radio_the_wipe), entao
-- nelas so trocamos nome e capa da radio original, sem mexer na tabela. A 11 fica de fora: o mod nao
-- sabe o nome dela, e sem nome nao da para trocar a capa.
local WHEEL_SLOT_ORDER: { number } = { 20, 19, 18, 17, 16, 15, 14, 13, 12, 10, 9, 8, 7, 6, 5, 4 }
-- Nenhuma vaga mexe mais na tabela do jogo (station_add): reinserir na mesma partida, ao
-- religar pelo Ctrl+F3, fazia o VISE republicar a vaga 16 e derrubava o jogo. Todas as vagas
-- agora so trocam nome e capa da radio original, que da para desfazer e refazer a vontade.
local WHEEL_PUBLISH_MIN_SLOT = 99
-- Roda do carro, tecla Q com o F3 aberto (salvo em "wheel_mode"), em ciclo:
--   "quatro"   so as 4 radios escolhidas no F3 com 1-4 (padrao, roda mais limpa)
--   "todas"    todas as radios do mod (ate 16 vagas)
--   "original" nenhuma: a roda fica 100% com as radios do jogo
--   "mundo"    as 16 melhores radios AO VIVO do mundo (Brasil, Miami e Mundo)
-- O tamanho da roda e sempre MAX_WHEEL_STATIONS: 4, 16, 0 ou 16.
local MAX_WHEEL_STATIONS = if vise.storage.get("wheel_mode") == "todas" or vise.storage.get("wheel_mode") == "mundo"
    then #WHEEL_SLOT_ORDER
    elseif vise.storage.get("wheel_mode") == "original" then 0
    else 4
-- A capa do quadradinho pode estar sob um nome diferente do nome da radio. O VISE so guarda
-- 16 trocas de capa no total, entao cada estacao usa uma so: o nome da capa, se for diferente.
local WHEEL_PICTURE_NAME_FIX: { [string]: string } = {
    radio_kaleidoscope_fm = "radio_kaleidoscope",
}
local function bind_wheel_picture(g: any, stock_name: string, pic_key: any): boolean
    local name = WHEEL_PICTURE_NAME_FIX[stock_name] or stock_name
    local ok_b, res = pcall(g.picture_bind, vise.mm3_64(name), pic_key)
    if not (ok_b and res == true) then
        vise.log(string.format("ViceWaves wheel: capa nao ligada em %s (%s)", name, tostring(res)))
    end
    return ok_b and res == true
end

local function wheel_slot_at(i: number): number
    return WHEEL_SLOT_ORDER[i] or -1
end
local wheel_stock_logged = false
local wheel_slot_refused: { [number]: boolean } = {}
local TOAST_SECONDS = 4.5

local state: PlaybackState = {
    connected = false,
    active_station = nil,
    active_name = nil,
    active_mode = nil,
    active_accent = nil,
    active_cover_slot = nil,
    header_gen = 0,
    footer_gen = 0,
    toast_gen = 0,
    ui_scale = 1,
    modal_gen = 0,
    playing = false,
    paused = false,
    auto_paused = false,
    is_vinheta = false,
    mission_active = false,
    clubs_gen = 0,
    track_title = "",
    track_artist = "",
    obs_hex = "",
    obs_station_hash = 0,
    obs_seq = 0,
    we_id = "",
    we_hash = 0,
    we_x = 0.0,
    we_y = 0.0,
    we_z = 0.0,
    we_vol = 0.0,
    we_indoor = false,
    we_seq = 0,
    we_vt_kind = 0,
    we_lpf_hz = 0,
    we_hpf_hz = 0,
    we_env = 0.0,
    we_occ_pct = 0,
    we_eq0_hz = 0,
    we_eq0_db = 0.0,
    we_eq0_q = 1.0,
    we_eq1_hz = 0,
    we_eq1_db = 0.0,
    we_eq1_q = 1.0,
    we_owned = false,
    last_sent_native_lpf = 0,
    last_sent_native_hpf = 0,
    last_sent_fm_static = 0.0,
    last_sent_eq0_hz = 0,
    last_sent_eq0_db = 0.0,
    last_sent_eq1_hz = 0,
    last_sent_eq1_db = 0.0,
    fm_static_smooth = 0.0,
    tunnel_hold = 0.0,
    veh_openness = function(veh: string?): number
        if veh == nil or not vise.native.handle_valid(veh) then
            return 0.0
        end
        local ok_cls, cls = pcall(vise.native.call, "VEHICLE::GET_VEHICLE_CLASS", "h->i32", veh)
        if ok_cls and type(cls) == "number" and (cls == 8 or cls == 13 or cls == 14) then
            return 1.0
        end
        local open = 0.0
        local ok_conv, is_conv = pcall(vise.native.call, "VEHICLE::IS_VEHICLE_A_CONVERTIBLE", "h,b->b", veh, false)
        if ok_conv and is_conv == true then
            local ok_rs, rs = pcall(vise.native.call, "VEHICLE::GET_CONVERTIBLE_ROOF_STATE", "h->i32", veh)
            if ok_rs and type(rs) == "number" and (rs == 1 or rs == 2 or rs == 3) then
                open = math.max(open, 0.90)
            end
        end
        for door = 0, 5 do
            local ok_da, ratio = pcall(vise.native.call, "VEHICLE::GET_VEHICLE_DOOR_ANGLE_RATIO", "h,i32->f32", veh, door)
            if ok_da and type(ratio) == "number" and ratio > 0.02 then
                open = math.max(open, math.clamp(ratio, 0.0, 1.0) * (if door == 5 then 0.85 else 0.92))
            end
            local ok_dd, dmg = pcall(vise.native.call, "VEHICLE::IS_VEHICLE_DOOR_DAMAGED", "h,i32->b", veh, door)
            if ok_dd and dmg == true then
                open = math.max(open, 0.85)
            end
        end
        local ok_wi, intact = pcall(vise.native.call, "VEHICLE::ARE_ALL_VEHICLE_WINDOWS_INTACT", "h->b", veh)
        if ok_wi and intact == false then
            open = math.min(1.0, open + 0.25)
        end
        return math.clamp(open, 0.0, 1.0)
    end,
    wheel_mode = if vise.storage.get("wheel_mode") == "todas"
        or vise.storage.get("wheel_mode") == "original"
        or vise.storage.get("wheel_mode") == "mundo"
        then tostring(vise.storage.get("wheel_mode"))
        else "quatro",
    track_index = 0,
    track_count = 0,
    elapsed = 0,
    duration = 0,
    volume = 0.75,
    duck = 1.0,
    stations_dir = "scripts/vicewaves_stations",
    error = nil,
    stations = {},
}

local grid_open = false
local selected_idx = 1
local scroll_row = 0
local last_sent_scroll_row = -1
local slot_modal_open = false
local slot_modal_target: StationSummary? = nil
local slot_modal_idx = 4
local categories: { string } = { "Todas" }
local active_category_idx = 1
local mod_enabled = vise.storage.get("mod_enabled") ~= false -- default: true
local car_only = vise.storage.get("car_only") ~= false -- default: true (car radio)
-- [M] no F3: com missao ativa, boate fica com o som original do jogo (musica da cena).
-- Fora de missao a boate toca as nossas estacoes. Padrao: ligado.
local mission_original_sound = vise.storage.get("mission_original_sound") ~= false
local club_yielded_to_mission = false
-- [K] no F3: Clima Dinamico de Leonida — chuva, temporal de fim de tarde, neblina e furacao raro.
-- So sorteia fora de missao e encerra a chuva se uma missao comecar. Padrao: ligado.
-- Tudo do clima fica numa tabela so: o script ja esta no limite de 200 locais do Luau.
local Wx: any = {
    boost = vise.storage.get("rain_boost") ~= false,
    AUTO_MORPH_SECS = 120.0, -- 2 min reais (1h no jogo) de transicao continua
    MANUAL_MORPH_SECS = 32.0, -- 32s de transicao suave ao confirmar escolha no F6
    JUMP_MORPH_SECS = 40.0, -- depois de dormir/Wasted com a tela ja aberta (8s dava para ver o ceu virar)
    sky_left = 0.0, -- quanto falta da transicao do ceu que o jogo esta fazendo agora
    queued = nil, -- proximo clima, esperando a transicao atual acabar
    SELECT_COMMIT_SECS = 1.4, -- janela de 1,4s para clicar F6 varias vezes sem bugar
    active = false,
    cur_a = "extrasunny",
    cur_b = "extrasunny",
    cur_blend = 0.0,
    morph_queue = {},
    release_after_morph = false,
    apply_cd = 0.0,
    -- 4 camadas fisicas acopladas (ceu + oceano + vento + pocas)
    cur_beaufort = 1.0,
    from_beaufort = 1.0,
    dst_beaufort = 1.0,
    last_beaufort_i = -1,
    cur_wind = 2.0,
    from_wind = 2.0,
    dst_wind = 2.0,
    cur_puddle = 0.0,
    dst_puddle = 0.0,
    morph_total_dur = 1.0,
    morph_total_elapsed = 0.0,
    -- Seletor manual F6 (spam-proof)
    manual_preset = "",
    manual_idx = 1,
    pending_id = "",
    pending_timer = 0.0,
    cur_preset = "clear",
    -- Ciclo vivo continuo de Leonida (vizinho-a-vizinho + deteccao de dormir/Wasted)
    phase_left = 180.0,
    last_clock_mins = -1,
    lightning_timer = 0.0,
    -- Badge discreto no HUD
    hud_enabled = true,
    hud_kind = "clear",
    hud_hour = 12,
    hud_min = 0,
    hud_poll = 0.0,
    hud_cam_ok = true,
    hud_alpha = 0.0,
    hud_hold = 6.0,
    hud_last_kind = "",
    hud_last_veh = false,
    hud_last_int = -1,
}
local in_vehicle = false
local game_paused = false
-- Relogio do jogo parado so conta como pausa se o tempo do jogo tambem congelou: missoes param o
-- relogio (PAUSE_CLOCK) com o jogo rodando, e isso deixava a radio muda no meio da missao.
local last_game_timer: number? = nil
local game_timer_frozen_secs = 0.0
-- Rede de seguranca do som: se calamos a radio/boate do jogo mas a nossa musica nao esta saindo
-- de verdade (posicao parada), devolvemos o som original. Pior caso vira radio do jogo, nunca silencio.
-- Rede de seguranca do silencio (tabela unica: o script esta no limite de 200 locais do Luau).
local Guard: any = { SECS = 3.0, last_elapsed = -1.0, last_track = -1, stalled_secs = 0.0, tripped = false, hit_at = -99.0, hit_ref_at = 0.0 }
local loading_screen_active = true
local post_load_grace = 1.25
local last_duck_factor = -1.0
local last_sent_pan = 0.0
local last_sent_muffle = 0.0
local last_auto_pause: boolean? = nil
local last_sent_game_paused: boolean? = nil
local last_sent_car_only: boolean? = nil
local last_sent_acoustic_mode = -1
local last_sent_reverb = -1.0
local dialogue_duck_mult = 1.0
local dialogue_duck_hold = 0.0
local cutscene_flag_secs = 0.0
local duck_log_timer = 0.0
local voice_quiet_secs = 99.0
local som_log_timer = 0.0
-- Dialogo de verdade (alguem falando, conversa de missao, cena): o plugin trava o DJ nessa hora.
local dialogue_active = false
local dialogue_last_source = ""
local passenger_speech_timer = 0.0
local passenger_speech_cached = false
local passenger_speech_source = ""
local last_sent_mod_enabled: boolean? = nil
local sync_retry_timer = 0.0
local ui_pulse_time = 0.0
local context_poll_timer = 0.0
local last_ctx_key = ""
local current_veh_model = ""
local current_veh_id = 0
local current_veh_is_rare = false
local fast_model_cache: { [string]: boolean } = {}

local function entity_numeric_id(ent: any): number
    if type(ent) == "number" then
        return math.floor(ent) % 4294967295
    end
    local s = tostring(ent or "")
    local hex = string.match(s, "0[xX]([0-9a-fA-F]+)")
    if hex ~= nil then
        return (tonumber(hex, 16) or 0) % 4294967295
    end
    return (tonumber(string.match(s, "(%d+)")) or 0) % 4294967295
end

-- 3D World Audio Environments: Vehicle Exterior (32m), Portable Speakers (28m), Nightclubs (52m)
local PORTABLE_SPEAKER_RANGE = 28.0
local CLUB_STAGE_RANGE = 52.0

local last_radio_veh: string? = nil
local portable_emitter: PortableEmitter? = nil
local world_radio_entity: string? = nil
local world_radio_owned = false
local f3_manual_owned = false
local last_select_req_station: string? = nil
local last_select_req_timer = 0.0
local last_consumed_obs_seq = 0
local personal_headphones_owned = false

local saved_clubs: { SavedClubZone } = {}
local last_seen_clubs_gen = 0
local active_club_station: string? = nil
local pre_club_station: string? = nil
local active_club_key: string? = nil
local club_entry_fired = false
local queued_club_station: string? = nil

local function reload_saved_clubs()
    local next_list: { SavedClubZone } = {}
    local raw_clubs = vise.storage.get("saved_clubs")
    if type(raw_clubs) == "table" then
        for _, item in ipairs(raw_clubs) do
            if type(item) == "table"
                and type(item.x) == "number"
                and type(item.y) == "number"
                and type(item.z) == "number"
                and type(item.station_id) == "string"
            then
                local sched: { ClubScheduleSlot }? = nil
                if type(item.schedule) == "table" then
                    sched = {}
                    for _, sl in ipairs(item.schedule) do
                        if type(sl) == "table" and type(sl.station_id) == "string" then
                            local sl_days: { any }? = nil
                            if type(sl.days) == "table" then
                                sl_days = sl.days
                            end
                            table.insert(sched :: { ClubScheduleSlot }, {
                                start_hour = tonumber(sl.start_hour) or 0,
                                end_hour = tonumber(sl.end_hour) or 0,
                                days = sl_days,
                                station_id = sl.station_id,
                            })
                        end
                    end
                end
                local rot: { ClubRotationBlock }? = nil
                if type(item.rotation) == "table" then
                    rot = {}
                    for _, rb in ipairs(item.rotation) do
                        if type(rb) == "table" and type(rb.station_id) == "string" and rb.station_id ~= "" then
                            table.insert(rot :: { ClubRotationBlock }, {
                                station_id = rb.station_id,
                                mins = math.max(0.25, tonumber(rb.mins) or 10.0),
                            })
                        end
                    end
                end
                table.insert(next_list, {
                    name = if type(item.name) == "string" then item.name else nil,
                    interior_id = tonumber(item.interior_id) or 0,
                    room_key = tonumber(item.room_key) or 0,
                    x = item.x,
                    y = item.y,
                    z = item.z,
                    station_id = item.station_id,
                    station_name = tostring(item.station_name or item.station_id),
                    range = tonumber(item.range),
                    door_range = tonumber(item.door_range),
                    reverb = tonumber(item.reverb),
                    entry_trigger = if type(item.entry_trigger) == "string" then item.entry_trigger else nil,
                    entry_track = if type(item.entry_track) == "string" then item.entry_track else nil,
                    entry_start_secs = tonumber(item.entry_start_secs),
                    mission_script = if type(item.mission_script) == "string" then item.mission_script else nil,
                    mission_entry_track = if type(item.mission_entry_track) == "string"
                        then item.mission_entry_track
                        else nil,
                    mission_entry_start_secs = tonumber(item.mission_entry_start_secs),
                    mission_station_id = if type(item.mission_station_id) == "string"
                        then item.mission_station_id
                        else nil,
                    schedule = sched,
                    rotation = rot,
                })
            end
        end
    end
    saved_clubs = next_list
end
reload_saved_clubs()

local toast_timer = 0.0
local last_seen_toast_gen = 0
local manual_toast_allow_timer = 0.0

-- Native GTA VI car radio wheel integration (VISE v0.4.0 `vise.gameui.radio.*` + `picture_bind`)
local STOCK_RADIO_CANDIDATES: { string } = {
    "radio_wktt",
    "radio_worldwide",
    "radio_worldwide_fm",
    "radio_worldwidefm",
    "radio_afrobank",
    "radio_afrobank_fm",
    "radio_afro_bank",
    "radio_backcountry",
    "radio_back_country",
    "radio_backcountry_radio",
    "radio_circoloco",
    "radio_circo_loco",
    "radio_circoloco_records",
    "radio_cocoteo",
    "radio_cocoteo_fm",
    "radio_dirtysouth",
    "radio_dirty_south",
    "radio_dirty_south_classics",
    "radio_emotion",
    "radio_emotion_983",
    "radio_emotion983",
    "radio_emotion_98_3",
    "radio_flash",
    "radio_flash_fm",
    "radio_flashfm",
    "radio_gloriana",
    "radio_gloriana_blues",
    "radio_glorianablues",
    "radio_honey",
    "radio_honey_fm",
    "radio_honeyfm",
    "radio_kaleidoscope",
    "radio_kaleidoscope_fm",
    "radio_leonida_jazz",
    "radio_leonidajazz",
    "radio_jazz",
    "radio_la_ola",
    "radio_laola",
    "radio_ola",
    "radio_on_u",
    "radio_onu",
    "radio_on_u_sound",
    "radio_onusound",
    "radio_stockyard",
    "radio_stockyard_fm",
    "radio_symphony",
    "radio_symphony_fm",
    "radio_the_chamber",
    "radio_chamber",
    "radio_thechamber",
    "radio_chamber_1066",
    "radio_the_wipe",
    "radio_wipe",
    "radio_thewipe",
    "radio_vrock",
    "radio_v_rock",
    "radio_vrock_fm",
    "radio_vice_city_fm",
    "radio_vicecity_fm",
    "radio_vicecityfm",
    "radio_vice_city",
    "radio_vicecity",
    "radio_vcrr",
    "radio_vice_city_rap",
    "radio_vicecityrap",
    "radio_rap",
    "radio_vault",
    "radio_the_vault",
    "radio_thevault",
    "radio_sniper",
    "radio_la_perle",
    "radio_laperle",
    "radio_mudclub",
    "radio_mud_club",
    "radio_thrillbilly",
    "radio_talk_01",
    "radio_talk_02",
    "radio_talk_wktt",
    "radio_talk_wipe",
}
local stock_radio_by_hash: { [number]: string }? = nil
local wheel_by_slot: { [number]: WheelSlotBinding } = {}
local wheel_by_hash: { [number]: WheelSlotBinding } = {}
local loaded_wheel_pics: { [number]: string } = {}
local wheel_setup_done = false
local wheel_rebuild_on_foot = false
local wheel_reload_requested = false
local wheel_rebuild_settle = 0.0
local wheel_setup_attempts = 0
local wheel_retry_timer = 1.0
-- Why the native wheel is not registered yet (logged once per change, never silent).
local wheel_wait_reason = ""

local function wheel_wait(reason: string)
    if reason ~= wheel_wait_reason then
        wheel_wait_reason = reason
        vise.log("ViceWaves wheel: aguardando - " .. reason)
    end
end
local wheel_owned = false
local last_wheel_station: string? = nil
local pending_wheel_key = ""
local pending_wheel_timer = 0.0
local car_radio_muted = false
local frontend_radio_disabled = false
local last_sent_mute_stock: boolean? = nil
local mute_dbg = ""
local last_sent_mute_world: boolean? = nil

-- Per-entity stock radio mute (cars, house stereos, portable speakers / caixinhas).
-- World radio objects (CObject) do NOT pass through the global radio voice path that the
-- Rust plugin silences, so we must zero `_SET_ENTITY_RADIO_VOLUME` on the exact entity while
-- ViceWaves owns it, and restore 1.0 as soon as we release it.
local muted_radio_entities: { [string]: boolean } = {}
local touched_radio_entities: { [string]: boolean } = {}

local function mute_entity_radio(h: string?)
    if h == nil or not vise.native.handle_valid(h) then
        return
    end
    touched_radio_entities[h] = true
    muted_radio_entities[h] = true
    -- Re-applied every tick: the game resets it when the player toggles the stereo/speaker.
    pcall(vise.native.call, "AUDIO::_SET_ENTITY_RADIO_VOLUME", "h,f32,b->b", h, 0.0, true)
end

local function release_entity_radios(release_all: boolean)
    for h, _ in pairs(muted_radio_entities) do
        if release_all or not touched_radio_entities[h] then
            if vise.native.handle_valid(h) then
                local ok_ex, ex = pcall(vise.native.call, "ENTITY::DOES_ENTITY_EXIST", "h->b", h)
                if ok_ex and ex == true then
                    pcall(vise.native.call, "AUDIO::_SET_ENTITY_RADIO_VOLUME", "h,f32,b->b", h, 1.0, true)
                end
            end
            muted_radio_entities[h] = nil
        end
    end
    touched_radio_entities = {}
end
-- Binary-verified GTA VI 1.0.2.1 `AUDIO::SET_AUDIO_FLAG` (`0x04C03EA0`) takes an integer index 0..84;
-- table @ 0x6681880 confirms index 3 == 0x3C9E76BA (`FrontendRadioDisabled`).
local FRONTEND_RADIO_DISABLED_FLAG = 3
local active_song_key_hash = 0
local active_artist_key_hash = 0
local logged_text_key_once = false
local last_native_song_label = ""
local last_native_artist_label = ""

-- ABI 1.1 shared-memory bridge + DLSS-FG-safe Live Canvas caches
local bridge_info: any = nil
do
    local ok, mod = pcall(require, "vicewaves_bridge")
    if ok and type(mod) == "table" and type(mod.header) == "string" then
        bridge_info = mod
    end
end
local last_bridge_seq = ""
local cmd_seq = 0
do
    local prev = vise.storage.get("cmd")
    if type(prev) == "table" and type(prev.seq) == "number" then
        cmd_seq = math.floor(prev.seq)
    end
end

local tile_canvases: { [number]: CanvasSlot } = {}
local header_canvas: CanvasSlot? = nil
local footer_canvas: CanvasSlot? = nil
local toast_canvas: CanvasSlot? = nil
local modal_canvas: CanvasSlot? = nil
local scratch_buf: buffer? = nil

-- ---------------------------------------------------------------------------
-- Pure helper functions (safe on both tick & render threads)
-- ---------------------------------------------------------------------------

local function clamp(v: number, lo: number, hi: number): number
    if v < lo then
        return lo
    end
    if v > hi then
        return hi
    end
    return v
end

local function parse_hex_color(hex: string?): (number, number, number)
    if type(hex) == "string" and #hex == 7 and string.sub(hex, 1, 1) == "#" then
        local r = tonumber(string.sub(hex, 2, 3), 16)
        local g = tonumber(string.sub(hex, 4, 5), 16)
        local b = tonumber(string.sub(hex, 6, 7), 16)
        if r and g and b then
            return r / 255.0, g / 255.0, b / 255.0
        end
    end
    return 1.0, 0.30, 0.58
end

local function split_pipe(line: string): { string }
    local out: { string } = {}
    local start = 1
    while true do
        local pos = string.find(line, "|", start, true)
        if pos == nil then
            table.insert(out, string.sub(line, start))
            break
        end
        table.insert(out, string.sub(line, start, pos - 1))
        start = pos + 1
    end
    return out
end

local function rebuild_categories()
    local prev_name = categories[active_category_idx] or "Todas"
    local next_cats: { string } = { "Todas" }
    local seen: { [string]: boolean } = { Todas = true }
    for _, st in ipairs(state.stations) do
        if st.category ~= "" and not seen[st.category] then
            seen[st.category] = true
            table.insert(next_cats, st.category)
        end
    end
    categories = next_cats
    local matched = 1
    for i, c in ipairs(categories) do
        if c == prev_name then
            matched = i
            break
        end
    end
    active_category_idx = matched
end

-- A fileira de baixo segue a aba escolhida no Q: "Ao Vivo" mostra so as radios ao vivo; as outras
-- abas, so as do mod. O plugin aplica a mesma regra em `stations_shown_in_mode`.
local function visible_stations(): { StationSummary }
    local want_live = state.wheel_mode == "mundo"
    local cat = if active_category_idx > 1 then categories[active_category_idx] else nil
    local out: { StationSummary } = {}
    for _, st in ipairs(state.stations) do
        if (st.is_live == true) == want_live and (cat == nil or st.category == cat) then
            table.insert(out, st)
        end
    end
    return out
end

local function current_visible_rows(vis_count: number): number
    if vis_count <= GRID_COLS then
        return 1
    end
    return MAX_VISIBLE_ROWS
end

local function emit_cmd(payload: { [string]: any })
    if payload.action == "stop" or payload.action == "next" or payload.action == "prev"
        or (payload.action == "set_enabled" and payload.enabled == false)
    then
        last_select_req_station = nil
        last_select_req_timer = 0.0
    elseif payload.action == "select" and type(payload.station) == "string" then
        last_select_req_station = payload.station
        last_select_req_timer = 0.35
    end
    if payload.action == "show_toast"
        or payload.action == "rescan"
        or (payload.action == "set_mode" and payload.notify == true)
        or (payload.action == "set_enabled" and payload.notify == true)
    then
        manual_toast_allow_timer = 1.5
    end
    cmd_seq += 1
    payload.seq = cmd_seq
    -- The plugin states in `vicewaves_bridge.luau` which channel it actually listens on:
    --   uses_events == true  -> host event bus (ABI 1.3+); storage only as fallback on emit failure
    --   uses_events == false -> plugin polls `.data/vicewaves.json` (ABI 1.1): storage is mandatory
    --   nil (older plugin)   -> send on both, so no command is ever silently lost
    local plugin_events = if bridge_info ~= nil then bridge_info.uses_events else nil
    local delivered = false
    if plugin_events ~= false then
        local ev = (vise :: any).events
        if type(ev) == "table" and type(ev.emit) == "function" then
            local ok_ev, ev_res = pcall(ev.emit, "vicewaves:cmd", payload)
            if ok_ev and ev_res ~= false and plugin_events == true then
                delivered = true
            end
        end
    end
    if not delivered then
        pcall(vise.storage.set, "cmd", payload)
    end
end

local function emit_ui_state()
    local slots: { string } = {}
    for i = 1, MAX_WHEEL_STATIONS do
        local b = wheel_by_slot[wheel_slot_at(i)]
        if b ~= nil then
            table.insert(slots, b.station_id)
        end
    end
    emit_cmd({
        action = "set_ui_state",
        wheel_slots = slots,
        modal_open = slot_modal_open,
        modal_target = if slot_modal_target ~= nil then slot_modal_target.id else "",
        modal_idx = slot_modal_idx,
        mission_sound = mission_original_sound,
        -- o F3 mostra os quatro modos da roda (tecla Q) com o ativo aceso
        wheel_mode = state.wheel_mode,
    })
end

local function request_select_station(station_id: string)
    if last_select_req_station == station_id and last_select_req_timer > 0 and not state.paused then
        return
    end
    emit_cmd({ action = "select", station = station_id, toggle = false })
end

local function ensure_selection_bounds()
    local vis = visible_stations()
    local count = #vis
    if count <= 0 then
        selected_idx = 1
        scroll_row = 0
        return
    end
    local vis_rows = current_visible_rows(count)
    selected_idx = clamp(selected_idx, 1, count)
    local cur_row = math.floor((selected_idx - 1) / GRID_COLS)
    if cur_row < scroll_row then
        scroll_row = cur_row
    elseif cur_row >= scroll_row + vis_rows then
        scroll_row = cur_row - vis_rows + 1
    end
    local max_scroll = math.max(0, math.ceil(count / GRID_COLS) - vis_rows)
    scroll_row = clamp(scroll_row, 0, max_scroll)
    if state.connected and scroll_row ~= last_sent_scroll_row then
        last_sent_scroll_row = scroll_row
        emit_cmd({ action = "set_scroll", row = scroll_row })
    end
end

local function switch_category(delta: number)
    if #categories <= 1 then
        return
    end
    active_category_idx = ((active_category_idx - 1 + delta) % #categories) + 1
    selected_idx = 1
    scroll_row = 0
    last_sent_scroll_row = 0
    ensure_selection_bounds()
    emit_cmd({ action = "set_category", index = active_category_idx - 1 })
end

-- ---------------------------------------------------------------------------
-- DLSS-FG-safe RGBA8 surface streaming via `vise.ui.canvas_*` (tick thread ONLY)
-- Uploads at most 1 surface per tick (0 stalls, 0 synchronous DX12 waits).
-- ---------------------------------------------------------------------------

-- Conta igual a do plugin (`scaled` em ui_render.rs), so com inteiros: 1 px de diferenca entorta a imagem.
local function ui_px(v: number): number
    return math.floor((v * math.floor(state.ui_scale * 1000 + 0.5) + 500) / 1000)
end

-- Pede as imagens do F3 no tamanho exato em que aparecem na tela (Guard.want_*, medidos no HUD).
local function request_ui_size()
    local want: number? = Guard.want_scale
    local tile: number? = Guard.want_tile
    if not state.connected or want == nil or tile == nil then
        return
    end
    if Guard.ui_low then
        want = 1.0
    end
    local scale = clamp(want :: number, 0.85, 1.5)
    if math.abs(scale - state.ui_scale) < 0.0015 and tile == Guard.tile_px then
        return
    end
    -- O plugin responde em poucos quadros; repetir a cada segundo cobre um pedido perdido.
    if ui_pulse_time - (Guard.size_asked_at or -9.0) < 1.0 then
        return
    end
    Guard.size_asked_at = ui_pulse_time
    emit_cmd({ action = "set_ui_scale", scale = scale, tile = tile })
end

-- Faltou memoria ou o VISE recusou a imagem. A coleta de lixo do Luau costuma liberar em alguns
-- quadros, entao so desce para 1x se continuar falhando, e so nesta sessao.
local function note_ui_failure()
    Guard.up = nil
    Guard.ui_fails = (Guard.ui_fails or 0) + 1
    if Guard.ui_fails >= 60 and not Guard.ui_low then
        Guard.ui_low = true
        Guard.ubuf = nil
        vise.log("ViceWaves F3: faltou memoria para a imagem nitida; usando a menor nesta sessao")
    end
end

-- Copia no maximo 640 KB por quadro. O topo do F3 inteiro de uma vez travava o jogo por ~50 ms e
-- enchia de lixo a memoria do script. `keep` guarda o buffer das imagens que mudam sempre.
local function upload_rgba_surface(
    existing: CanvasSlot?,
    addr_hex: any,
    w: number,
    h: number,
    target_gen: number,
    keep: string?
): CanvasSlot?
    if type(addr_hex) ~= "string" or w < 16 or h < 16 or w > 2048 or h > 2048 then
        return existing
    end
    local base = tonumber(addr_hex)
    if base == nil then
        return existing
    end

    local total_bytes = w * h * 4
    local job: any = Guard.up
    if job == nil or job.addr ~= addr_hex or job.gen ~= target_gen or job.w ~= w or job.h ~= h then
        if Guard.ubuf == nil then
            Guard.ubuf = {}
        end
        local buf: buffer? = if keep ~= nil then Guard.ubuf[keep] else nil
        if buf == nil or buffer.len(buf :: buffer) ~= total_bytes then
            if keep ~= nil then
                Guard.ubuf[keep] = nil
            end
            buf = nil
            local ok_new, made = pcall(buffer.create, total_bytes)
            if not ok_new or made == nil then
                note_ui_failure()
                return existing
            end
            buf = made
            if keep ~= nil then
                Guard.ubuf[keep] = buf
            end
        end
        job = { addr = addr_hex, gen = target_gen, w = w, h = h, off = 0, buf = buf }
        Guard.up = job
    end
    local pixels: buffer = job.buf

    local stop_at = math.min(total_bytes, job.off + 640 * 1024)
    while job.off < stop_at do
        local n = math.min(4096, total_bytes - job.off)
        local ok_read, chunk = pcall(vise.memory.read, base + job.off, n)
        if not ok_read or chunk == nil or buffer.len(chunk) < n then
            note_ui_failure()
            return existing
        end
        buffer.copy(pixels, job.off, chunk, 0, n)
        job.off += n
    end
    if job.off < total_bytes then
        return existing -- continua no proximo quadro
    end
    Guard.up = nil

    local fresh = not (existing ~= nil and existing.w == w and existing.h == h)
    if fresh and existing ~= nil then
        -- tamanho mudou: libera o canvas velho antes (o VISE limita a 16)
        pcall(vise.ui.canvas_destroy, existing.id)
        existing = nil
    end
    local cid: number? = if not fresh then (existing :: CanvasSlot).id else vise.ui.canvas_create(w, h)
    if cid == nil then
        note_ui_failure()
        return existing
    end

    if vise.ui.canvas_update(cid, pixels, w * 4) then
        Guard.ui_fails = 0
        return { id = cid, gen = target_gen, w = w, h = h }
    end
    if fresh then
        pcall(vise.ui.canvas_destroy, cid)
    end
    note_ui_failure()
    return existing
end

local function sync_one_ui_surface()
    if bridge_info == nil or not vise.ui.available() or type(vise.memory) ~= "table" then
        return
    end
    request_ui_size()

    -- 1. Header surface + category filter tabs (1024 x 114)
    local hdr_info = bridge_info.header_ui
    if state.header_gen > 0 and type(hdr_info) == "table" then
        if header_canvas == nil or header_canvas.gen ~= state.header_gen then
            header_canvas = upload_rgba_surface(
                header_canvas,
                hdr_info.addr,
                ui_px(hdr_info.w or 1024),
                ui_px(hdr_info.h or 300),
                state.header_gen,
                "topo"
            )
            return
        end
    end

    -- 2. Footer surface (1024 x 116) — skip re-uploading while grid is closed unless never loaded
    local ftr_info = bridge_info.footer_ui
    if state.footer_gen > 0 and type(ftr_info) == "table" and (grid_open or footer_canvas == nil) then
        if footer_canvas == nil or footer_canvas.gen ~= state.footer_gen then
            footer_canvas = upload_rgba_surface(
                footer_canvas,
                ftr_info.addr,
                ui_px(ftr_info.w or 1024),
                ui_px(ftr_info.h or 88),
                state.footer_gen,
                "rodape"
            )
            return
        end
    end

    -- 3. Floating Toast surface (400 x 72)
    local tst_info = bridge_info.toast_ui
    if state.toast_gen > 0 and type(tst_info) == "table" then
        if toast_canvas == nil or toast_canvas.gen ~= state.toast_gen then
            toast_canvas = upload_rgba_surface(
                toast_canvas,
                tst_info.addr,
                ui_px(tst_info.w or 400),
                ui_px(tst_info.h or 72),
                state.toast_gen
            )
            return
        end
    end

    -- 3b. Favorite / Replace Car Slot Modal surface (560 x 392)
    local mdl_info = bridge_info.modal_ui
    if slot_modal_open and state.modal_gen > 0 and type(mdl_info) == "table" then
        if modal_canvas == nil or modal_canvas.gen ~= state.modal_gen then
            modal_canvas = upload_rgba_surface(
                modal_canvas,
                mdl_info.addr,
                ui_px(mdl_info.w or 560),
                ui_px(mdl_info.h or 392),
                state.modal_gen
            )
            return
        end
    end

    -- 4. Station Tile cards (up to 12 slots, 256 x 256 each)
    local tiles_tbl = bridge_info.tiles
    local dim: number = Guard.tile_px or 236
    if type(tiles_tbl) ~= "table" then
        return
    end

    local function try_upload_station_tile(st: StationSummary): boolean
        local slot = st.cover_slot
        if slot ~= nil and st.tile_gen > 0 then
            local existing = tile_canvases[slot]
            if existing == nil or existing.gen ~= st.tile_gen then
                local updated = upload_rgba_surface(existing, tiles_tbl[slot + 1], dim, dim, st.tile_gen, "cartao")
                if updated ~= nil and updated ~= existing then
                    updated.station_id = st.id
                    tile_canvases[slot] = updated
                end
                return true
            end
        end
        return false
    end

    local vis = visible_stations()
    if #vis > 0 then
        local vis_rows = current_visible_rows(#vis)
        local start_idx = scroll_row * GRID_COLS + 1
        local end_idx = math.min(#vis, start_idx + GRID_COLS * vis_rows - 1)
        for idx = start_idx, end_idx do
            if try_upload_station_tile(vis[idx]) then
                return
            end
        end
    end

    for _, st in ipairs(state.stations) do
        if try_upload_station_tile(st) then
            return
        end
    end
end

-- ---------------------------------------------------------------------------
-- State decoders (ABI 1.1 shared-memory wire format + ABI 1.3+ JSON events)
-- ---------------------------------------------------------------------------

local function apply_wire_state(raw: string)
    local stations: { StationSummary } = {}
    local kv: { [string]: string } = {}

    for line in string.gmatch(raw, "[^\n]+") do
        if string.sub(line, 1, 3) == "ST|" then
            local parts = split_pipe(line)
            if #parts >= 12 then
                local slot_num = tonumber(parts[7])
                local wheel_opt: boolean? = nil
                if parts[15] == "1" then
                    wheel_opt = true
                elseif parts[15] == "0" then
                    wheel_opt = false
                end
                table.insert(stations, {
                    id = parts[2],
                    name = if parts[3] ~= "" then parts[3] else parts[2],
                    subtitle = parts[4],
                    category = parts[13] or "",
                    club = parts[14] == "1",
                    wheel = wheel_opt,
                    mode = if parts[5] ~= "" then parts[5] else "radio",
                    accent = if parts[6] ~= "" then parts[6] else "#ff4d94",
                    cover_slot = slot_num,
                    track_count = tonumber(parts[8]) or 0,
                    vinheta_count = tonumber(parts[9]) or 0,
                    saved_track = tonumber(parts[10]) or 0,
                    saved_pos = tonumber(parts[11]) or 0,
                    tile_gen = tonumber(parts[12]) or 0,
                    is_live = parts[16] == "1",
                })
            end
        else
            local eq = string.find(line, "=", 1, true)
            if eq ~= nil then
                kv[string.sub(line, 1, eq - 1)] = string.sub(line, eq + 1)
            end
        end
    end

    local function opt_str(k: string): string?
        local v = kv[k]
        if v == nil or v == "" then
            return nil
        end
        return v
    end

    if not state.connected then
        Guard.send_ui_state = true
    end
    state.connected = true
    state.active_station = opt_str("A")
    state.active_name = opt_str("N")
    state.active_mode = opt_str("M")
    state.active_accent = opt_str("C")
    state.active_cover_slot = tonumber(kv["KS"] or "")
    state.header_gen = tonumber(kv["HG"] or "") or state.header_gen
    state.footer_gen = tonumber(kv["FG"] or "") or state.footer_gen
    local new_toast_gen = tonumber(kv["NG"] or "") or state.toast_gen
    state.toast_gen = new_toast_gen
    -- fator das imagens do F3 e lado do cartao de radio, em pixels da tela
    state.ui_scale = math.clamp(tonumber(kv["US"] or "") or 1, 0.85, 2)
    Guard.tile_px = tonumber(kv["TP"] or "") or 236
    state.modal_gen = tonumber(kv["MG"] or "") or state.modal_gen
    state.playing = kv["P"] == "1"
    state.paused = kv["U"] == "1"
    state.auto_paused = kv["Z"] == "1"
    state.is_vinheta = kv["V"] == "1"
    state.mission_active = kv["MF"] == "1"
    local new_clubs_gen = tonumber(kv["CG"] or "") or state.clubs_gen
    state.clubs_gen = new_clubs_gen
    state.track_title = kv["T"] or ""
    state.track_artist = kv["A2"] or ""
    local oe_raw = kv["OE"]
    if type(oe_raw) == "string" and oe_raw ~= "" then
        local oe_parts = split_pipe(oe_raw)
        if #oe_parts >= 3 then
            state.obs_hex = oe_parts[1]
            state.obs_station_hash = tonumber(oe_parts[2]) or 0
            state.obs_seq = tonumber(oe_parts[3]) or 0
        end
    end
    local we_raw = kv["WE"]
    if type(we_raw) == "string" and we_raw ~= "" then
        local we_parts = split_pipe(we_raw)
        if #we_parts >= 8 then
            state.we_id = we_parts[1]
            state.we_hash = tonumber(we_parts[2]) or 0
            state.we_x = tonumber(we_parts[3]) or 0.0
            state.we_y = tonumber(we_parts[4]) or 0.0
            state.we_z = tonumber(we_parts[5]) or 0.0
            state.we_vol = tonumber(we_parts[6]) or 0.0
            state.we_indoor = we_parts[7] == "1"
            state.we_seq = tonumber(we_parts[8]) or 0
            state.we_vt_kind = tonumber(we_parts[9]) or 0
            state.we_lpf_hz = tonumber(we_parts[10]) or 0
            state.we_hpf_hz = tonumber(we_parts[11]) or 0
            state.we_env = tonumber(we_parts[12]) or 0.0
            state.we_occ_pct = tonumber(we_parts[13]) or 0
            state.we_eq0_hz = tonumber(we_parts[14]) or 0
            state.we_eq0_db = tonumber(we_parts[15]) or 0.0
            state.we_eq0_q = tonumber(we_parts[16]) or 1.0
            state.we_eq1_hz = tonumber(we_parts[17]) or 0
            state.we_eq1_db = tonumber(we_parts[18]) or 0.0
            state.we_eq1_q = tonumber(we_parts[19]) or 1.0
        else
            state.we_id = ""
            state.we_hash = 0
            state.we_vol = 0.0
            state.we_vt_kind = 0
            state.we_lpf_hz = 0
            state.we_hpf_hz = 0
            state.we_env = 0.0
            state.we_occ_pct = 0
            state.we_eq0_hz = 0
            state.we_eq0_db = 0.0
            state.we_eq0_q = 1.0
            state.we_eq1_hz = 0
            state.we_eq1_db = 0.0
            state.we_eq1_q = 1.0
        end
    else
        state.we_id = ""
        state.we_hash = 0
        state.we_vol = 0.0
        state.we_vt_kind = 0
        state.we_lpf_hz = 0
        state.we_hpf_hz = 0
        state.we_env = 0.0
        state.we_occ_pct = 0
        state.we_eq0_hz = 0
        state.we_eq0_db = 0.0
        state.we_eq0_q = 1.0
        state.we_eq1_hz = 0
        state.we_eq1_db = 0.0
        state.we_eq1_q = 1.0
    end
    state.track_index = tonumber(kv["I"]) or 0
    state.track_count = tonumber(kv["L"]) or 0
    state.elapsed = tonumber(kv["E"]) or 0
    state.duration = tonumber(kv["D"]) or 0
    state.volume = tonumber(kv["O"]) or state.volume
    state.duck = tonumber(kv["K2"]) or 1.0
    if kv["R"] ~= nil and kv["R"] ~= "" then
        state.stations_dir = kv["R"]
    end
    state.error = opt_str("X")
    state.stations = stations
    rebuild_categories()
    ensure_selection_bounds()

    if new_clubs_gen > last_seen_clubs_gen then
        last_seen_clubs_gen = new_clubs_gen
        reload_saved_clubs()
        if Guard.rescan_pending then
            -- F11 terminou de verdade: so agora o banco de capas do plugin esta atualizado. O
            -- recarregamento por tempo (1,5 s) podia pegar as capas antigas em bibliotecas grandes.
            Guard.rescan_pending = false
            Guard.wheel_slot_tile = nil
            for _, b in pairs(wheel_by_slot) do
                b.pic_key = nil
            end
            Guard.pic_retry_left = 10
            Guard.pic_retry_timer = 0.1
        end
    end

    if new_toast_gen > last_seen_toast_gen then
        last_seen_toast_gen = new_toast_gen
        if manual_toast_allow_timer > 0.0 then
            toast_timer = TOAST_SECONDS
        end
    end
end

local function poll_memory_bridge()
    if bridge_info == nil or type(vise.memory) ~= "table" then
        return
    end
    local header = vise.memory.read_string(bridge_info.header)
    if type(header) ~= "string" or header == "" or header == last_bridge_seq then
        return
    end
    local parts = split_pipe(header)
    if #parts < 3 then
        return
    end
    local active_buf = tonumber(parts[2])
    local chunks = tonumber(parts[3])
    if active_buf == nil or chunks == nil or chunks < 1 or chunks > 6 then
        return
    end
    local addrs = if active_buf == 0 then bridge_info.buf0 else bridge_info.buf1
    if type(addrs) ~= "table" then
        return
    end

    local pieces: { string } = {}
    for i = 1, chunks do
        local addr = addrs[i]
        if type(addr) ~= "string" then
            return
        end
        local s = vise.memory.read_string(addr)
        if type(s) ~= "string" then
            return
        end
        table.insert(pieces, s)
    end

    local header_after = vise.memory.read_string(bridge_info.header)
    if header_after ~= header then
        return
    end

    last_bridge_seq = header
    apply_wire_state(table.concat(pieces))
end

-- Note: `poll_memory_bridge()` is the single authoritative state + canvas-gen reader across
-- both VISE ABI 1.1 (v0.4.0) and ABI 1.3–1.5 (v0.5.0+).

-- ---------------------------------------------------------------------------
-- Native GTA VI car radio wheel integration (tick thread ONLY)
-- Registers ViceWaves stations on the native LB/RB (L1/R1) car radio bar using
-- VISE v0.4.0 `vise.gameui.radio.station_add` + `picture_load` + `picture_bind`
-- + `VISE::_SET_TEXT_LABEL`. Zero game files modified; 100% DLSS-FG safe.
-- ---------------------------------------------------------------------------

local function make_nul_buf(words: string): buffer
    local b = buffer.create(#words + 1)
    buffer.writestring(b, 0, words)
    return b
end

local function ensure_stock_hash_table(): { [number]: string }
    if stock_radio_by_hash ~= nil then
        return stock_radio_by_hash
    end
    local map: { [number]: string } = {}
    for _, name in ipairs(STOCK_RADIO_CANDIDATES) do
        map[vise.joaat(name)] = name
    end
    stock_radio_by_hash = map
    return map
end

-- Capas da roda: o VISE tem um limite fixo de 16 vagas de imagem e o picture_release falha quando
-- a roda nativa ainda segura referencia da textura. Usando 16 nomes fixos ("vw_slot_1..16") com
-- vise.gameui.picture_rgba, cada troca de radio ou de modo (Q) sobrescreve a textura da propria
-- vaga no lugar (in-place) sem precisar liberar nem estourar o limite de 16 imagens.
local function load_wheel_pic(g: any, wheel_pos: number, tile_idx: number): string?
    if type(g) ~= "table" or wheel_pos < 1 or wheel_pos > #WHEEL_SLOT_ORDER then
        return nil
    end
    if loaded_wheel_pics[wheel_pos] ~= nil
        and type(Guard.wheel_slot_tile) == "table"
        and Guard.wheel_slot_tile[wheel_pos] == tile_idx
    then
        return loaded_wheel_pics[wheel_pos]
    end

    -- Caminho principal: atualizacao in-place via vise.gameui.picture_rgba lendo do banco em memoria.
    if type(g.picture_rgba) == "function"
        and bridge_info ~= nil
        and type(bridge_info.wheel_tiles) == "table"
        and type(vise.memory) == "table"
    then
        local addr_hex = bridge_info.wheel_tiles[tile_idx + 1]
        local base = if type(addr_hex) == "string" then tonumber(addr_hex) else nil
        if base ~= nil then
            local dim = if type(bridge_info.tile_dim) == "number" then math.floor(bridge_info.tile_dim) else 236
            local total_bytes = dim * dim * 4
            local ok_buf = pcall(function()
                if scratch_buf == nil or buffer.len(scratch_buf :: buffer) ~= total_bytes then
                    scratch_buf = nil
                    scratch_buf = buffer.create(total_bytes)
                end
            end)
            if not ok_buf or scratch_buf == nil then
                if type(Guard.pic_err_logged) ~= "table" then
                    Guard.pic_err_logged = {}
                end
                if not Guard.pic_err_logged[wheel_pos] then
                    Guard.pic_err_logged[wheel_pos] = true
                    vise.log(string.format("ViceWaves wheel: aviso buffer(%dx%d) para vaga %d falhou", dim, dim, wheel_pos))
                end
                return nil
            end
            local pixels = scratch_buf :: buffer
            local off = 0
            local read_ok = true
            while off < total_bytes do
                local n = math.min(4096, total_bytes - off)
                local ok_read, chunk = pcall(vise.memory.read, base + off, n)
                if not ok_read or chunk == nil or buffer.len(chunk) < n then
                    read_ok = false
                    break
                end
                buffer.copy(pixels, off, chunk, 0, n)
                off += n
            end
            if not read_ok then
                if type(Guard.pic_err_logged) ~= "table" then
                    Guard.pic_err_logged = {}
                end
                if not Guard.pic_err_logged[wheel_pos] then
                    Guard.pic_err_logged[wheel_pos] = true
                    vise.log(string.format("ViceWaves wheel: aviso leitura RGBA da capa tile_%d para vw_slot_%d", tile_idx, wheel_pos))
                end
                return nil
            end
            local slot_name = string.format("vw_slot_%d", wheel_pos)
            local ok_p, key_or_false, pic_err = pcall(g.picture_rgba, slot_name, dim, dim, pixels)
            if ok_p and type(key_or_false) == "string" then
                loaded_wheel_pics[wheel_pos] = key_or_false
                if type(Guard.wheel_slot_tile) ~= "table" then
                    Guard.wheel_slot_tile = {}
                end
                Guard.wheel_slot_tile[wheel_pos] = tile_idx
                if type(Guard.pic_err_logged) == "table" then
                    Guard.pic_err_logged[wheel_pos] = nil
                end
                return key_or_false
            end
            if type(Guard.pic_err_logged) ~= "table" then
                Guard.pic_err_logged = {}
            end
            if not Guard.pic_err_logged[wheel_pos] then
                Guard.pic_err_logged[wheel_pos] = true
                vise.log(string.format(
                    "ViceWaves wheel: aviso picture_rgba(%s, tile_%d): %s",
                    slot_name,
                    tile_idx,
                    tostring(if ok_p then pic_err else key_or_false)
                ))
            end
            return nil
        end
    end

    -- Fallback para plugin .asi antigo sem `wheel_tiles`: carrega PNG pelo picture_load.
    if type(g.picture_load) ~= "function" then
        return nil
    end
    local rel = string.format("vicewaves_tiles/tile_%d.png", tile_idx)
    local tex = string.format("vw_wheel_%d", tile_idx)
    local ok_p, key_or_false, pic_err = pcall(g.picture_load, rel, tex)
    if ok_p and type(key_or_false) == "string" then
        loaded_wheel_pics[wheel_pos] = key_or_false
        if type(Guard.wheel_slot_tile) ~= "table" then
            Guard.wheel_slot_tile = {}
        end
        Guard.wheel_slot_tile[wheel_pos] = tile_idx
        if type(Guard.pic_err_logged) == "table" then
            Guard.pic_err_logged[wheel_pos] = nil
        end
        return key_or_false
    end
    if type(Guard.pic_err_logged) ~= "table" then
        Guard.pic_err_logged = {}
    end
    if not Guard.pic_err_logged[wheel_pos] then
        Guard.pic_err_logged[wheel_pos] = true
        vise.log(string.format(
            "ViceWaves wheel: aviso picture_load(%s): %s",
            rel,
            tostring(if ok_p then pic_err else key_or_false)
        ))
    end
    return nil
end

local function find_station_by_id(id: string): StationSummary?
    for _, st in ipairs(state.stations) do
        if st.id == id then
            return st
        end
    end
    return nil
end

local function get_wheel_slot_for_station(station_id: string): number?
    for i = 1, MAX_WHEEL_STATIONS do
        local b = wheel_by_slot[wheel_slot_at(i)]
        if b ~= nil and b.station_id == station_id then
            return i
        end
    end
    return nil
end

-- Sonda SO DE LEITURA das radios escondidas (indices depois das liberadas). Nao libera nada,
-- nao mexe na roda. Grava so codigos numericos, nunca nomes (evita spoiler da historia).
local hidden_probe_next = -1
local hidden_probe_timer = 0.0
-- Ferramenta de pesquisa: desligada para o jogador (enchia o vise.log com ~30 linhas por sessao e o
-- VISE descartava avisos uteis). Para usar, grave "debug_sonda": true em .data/vicewaves.json.
local hidden_probe_done = vise.storage.get("debug_sonda") ~= true
local HIDDEN_PROBE_LAST = 140
local function tick_hidden_probe(dt: number)
    if hidden_probe_done or not wheel_setup_done then
        return
    end
    hidden_probe_timer -= dt
    if hidden_probe_timer > 0 then
        return
    end
    hidden_probe_timer = 0.5
    if hidden_probe_next < 0 then
        local ok_u, unlocked = pcall(vise.native.call, "AUDIO::GET_NUM_UNLOCKED_RADIO_STATIONS", "->i32")
        if not ok_u or type(unlocked) ~= "number" then
            vise.log("ViceWaves sonda: sem contagem de liberadas, sonda cancelada")
            hidden_probe_done = true
            return
        end
        vise.log(string.format("ViceWaves sonda: %d liberadas; lendo escondidas %d..%d (so codigos)", unlocked, unlocked, HIDDEN_PROBE_LAST))
        hidden_probe_next = unlocked
        return
    end
    local first = hidden_probe_next
    local last = math.min(first + 7, HIDDEN_PROBE_LAST)
    -- Linha antes da leitura: se o jogo cair, o log mostra em qual grupo.
    vise.log(string.format("ViceWaves sonda: lendo %d..%d", first, last))
    local parts: { string } = {}
    local zeros = 0
    for i = first, last do
        local ok_n, h = pcall(vise.native.call, "AUDIO::GET_RADIO_STATION_NAME", "i32->u32", i)
        local hn = if ok_n and type(h) == "number" then h else 0
        if hn == 0 then
            zeros += 1
        end
        table.insert(parts, string.format("%d=0x%08X", i, hn))
    end
    vise.log("ViceWaves sonda: " .. table.concat(parts, " "))
    hidden_probe_next = last + 1
    if hidden_probe_next > HIDDEN_PROBE_LAST or zeros == (last - first + 1) then
        vise.log(string.format("ViceWaves sonda: fim (parou em %d)", last))
        hidden_probe_done = true
    end
end

local function try_setup_native_wheel(dt: number)
    if wheel_reload_requested then
        return
    end
    if wheel_setup_done then
        -- Fica de olho em capas que faltaram ou precisam ser atualizadas (ex.: apos F11).
        if (Guard.pic_retry_left or 0) > 0 then
            Guard.pic_retry_timer = (Guard.pic_retry_timer or 1.0) - dt
            if Guard.pic_retry_timer <= 0 then
                Guard.pic_retry_timer = 1.0
                Guard.pic_retry_left = (Guard.pic_retry_left or 1) - 1
                local g_r: any = (vise :: any).gameui
                local missing = 0
                if type(g_r) == "table" and (type(g_r.picture_rgba) == "function" or type(g_r.picture_load) == "function") then
                    for _, binding in pairs(wheel_by_slot) do
                        if binding.pic_key == nil and binding.stock_name ~= nil then
                            missing += 1
                            local tidx = -1
                            for idx, st in ipairs(state.stations) do
                                if st.id == binding.station_id then
                                    tidx = idx - 1
                                    break
                                end
                            end
                            if tidx >= 0 then
                                local pk = load_wheel_pic(g_r, binding.wheel_pos, tidx)
                                if pk ~= nil then
                                    binding.pic_key = pk
                                    if type(g_r.picture_bind) == "function" then
                                        bind_wheel_picture(g_r, binding.stock_name, pk)
                                    end
                                    missing -= 1
                                end
                            end
                        end
                    end
                end
                if missing == 0 then
                    Guard.pic_retry_left = 0
                    if type(Guard.pic_err_logged) == "table" and next(Guard.pic_err_logged) ~= nil then
                        Guard.pic_err_logged = nil
                        vise.log("ViceWaves wheel: todas as capas do mod de volta na roda")
                    end
                end
            end
        end
        return
    end
    if MAX_WHEEL_STATIONS == 0 then
        -- modo "original" (tecla Q): nada a montar, a roda e so do jogo
        wheel_setup_done = true
        return
    end
    if not state.connected then
        wheel_wait("script ainda sem conexao com o plugin de audio")
        return
    end
    if #state.stations == 0 then
        wheel_wait("plugin conectado mas sem estacoes (confira scripts/vicewaves_stations)")
        return
    end
    if not vise.native.available() then
        wheel_wait("chamadas nativas do jogo indisponiveis")
        return
    end
    local g: any = (vise :: any).gameui
    if type(g) ~= "table" or type(g.available) ~= "function" or not g.available() then
        wheel_wait("interface do jogo (gameui) ainda nao disponivel")
        return
    end
    if type(g.radio) ~= "table" or type(g.radio.station_add) ~= "function" then
        vise.log("ViceWaves wheel: este VISE nao tem gameui.radio.station_add; roda nativa desativada (use F3)")
        wheel_setup_done = true
        return
    end

    -- Religado pelo Ctrl+F3: trocar as estacoes da roda com a radio do jogo tocando no carro
    -- derruba o jogo. A roda so e montada de novo quando o jogador estiver fora do carro.
    -- Religado pelo Ctrl+F3 no carro: a radio do jogo fica calada (com aviso de carregando) e a
    -- roda so e remontada 2 s depois, igual ao recarregamento do script, que nunca travou.
    if wheel_rebuild_on_foot and in_vehicle then
        if not frontend_radio_disabled then
            wheel_rebuild_settle = 2.0
            wheel_wait("religado no carro: calando a radio do jogo antes de montar a roda")
            return
        end
        if wheel_rebuild_settle > 0 then
            wheel_rebuild_settle -= dt
            return
        end
    end

    wheel_retry_timer -= dt
    if wheel_retry_timer > 0 then
        return
    end
    -- Never give up: the game may unlock its radio list late (loading screens, cutscenes,
    -- save loading). Retry fast at first, then every 5 s; each try is one native call.
    wheel_setup_attempts += 1
    wheel_retry_timer = if wheel_setup_attempts < 20 then 1.5 else 5.0

    local ok_u, unlocked = pcall(vise.native.call, "AUDIO::GET_NUM_UNLOCKED_RADIO_STATIONS", "->i32")
    if not ok_u or type(unlocked) ~= "number" then
        wheel_wait("jogo nao respondeu GET_NUM_UNLOCKED_RADIO_STATIONS (" .. tostring(unlocked) .. ")")
        return
    end
    if unlocked < 22 then
        wheel_wait(string.format("jogo liberou so %d radios (precisa 22 para usar os slots 17-20)", unlocked))
        return
    end

    -- Choose up to 4 stations for the native L1/R1 wheel:
    -- 1. User's saved custom layout from in-game [1/2/3/4] swaps (`vise.storage.get("wheel_slots")`)
    -- 2. Stations explicitly marked `wheel = true` in `station.ini`
    -- 3. Otherwise the first non-club stations (unless `wheel = false`)
    local wheel_picks: { { st: StationSummary, tile_idx: number } } = {}
    local picked_ids: { [string]: boolean } = {}
    if state.wheel_mode == "mundo" then
        -- Modo "mundo": somente radios AO VIVO do mundo (nunca mistura com offline)
        for idx, st in ipairs(state.stations) do
            if #wheel_picks < MAX_WHEEL_STATIONS and not picked_ids[st.id] and st.is_live then
                table.insert(wheel_picks, { st = st, tile_idx = idx - 1 })
                picked_ids[st.id] = true
            end
        end
    else
        -- Pasta sem musica ou radio ao vivo nao entra nos modos offline da roda.
        local function wheel_eligible(st: StationSummary): boolean
            return not st.is_live and st.wheel ~= false and not st.club and st.track_count > 0
        end
        local function add_saved(saved: any)
            if type(saved) ~= "table" then
                return
            end
            for _, sid in ipairs(saved) do
                if #wheel_picks < MAX_WHEEL_STATIONS and type(sid) == "string" and not picked_ids[sid] then
                    for idx, st in ipairs(state.stations) do
                        if st.id == sid and not st.is_live then
                            table.insert(wheel_picks, { st = st, tile_idx = idx - 1 })
                            picked_ids[st.id] = true
                            break
                        end
                    end
                end
            end
        end
        -- Ordem que o jogador montou no modo "todas" (inclusive a vaga 1) vem antes de tudo.
        if state.wheel_mode == "todas" then
            add_saved(vise.storage.get("wheel_slots_todas"))
        end
        -- Estacao de conversa (podcast) primeiro: ela cai na vaga 20, a WKTT, que e radio de conversa
        -- no jogo. Assim as estacoes de musica ficam em vagas de musica e o R2 de dancar aparece nelas.
        for idx, st in ipairs(state.stations) do
            -- Com so 4 vagas, quem manda e a escolha 1-4 do jogador: o podcast nao toma a primeira.
            if MAX_WHEEL_STATIONS > 4 and #wheel_picks < MAX_WHEEL_STATIONS and not picked_ids[st.id] and wheel_eligible(st) and st.mode == "podcast" then
                table.insert(wheel_picks, { st = st, tile_idx = idx - 1 })
                picked_ids[st.id] = true
            end
        end
        add_saved(vise.storage.get("wheel_slots"))
        for idx, st in ipairs(state.stations) do
            if #wheel_picks < MAX_WHEEL_STATIONS and not picked_ids[st.id] and not st.is_live and st.wheel == true then
                table.insert(wheel_picks, { st = st, tile_idx = idx - 1 })
                picked_ids[st.id] = true
            end
        end
        for idx, st in ipairs(state.stations) do
            if #wheel_picks < MAX_WHEEL_STATIONS and not picked_ids[st.id] and wheel_eligible(st) then
                table.insert(wheel_picks, { st = st, tile_idx = idx - 1 })
                picked_ids[st.id] = true
            end
        end
    end

    local lookup = ensure_stock_hash_table()
    local registered_any = false
    -- Uma estacao por vez, com intervalo: se uma vaga derrubar o jogo, o log mostra qual foi.
    local added_this_pass = false
    -- Uma vez por sessao: o que o jogo tem em cada vaga da roda, para saber quais sao de conversa.
    if not wheel_stock_logged then
        wheel_stock_logged = true
        -- Uma linha por grupo: o log do VISE corta muitas linhas no mesmo instante.
        local parts: { string } = {}
        for s = 0, unlocked - 1 do
            local ok_n, h = pcall(vise.native.call, "AUDIO::GET_RADIO_STATION_NAME", "i32->u32", s)
            local hn = if ok_n and type(h) == "number" then h else 0
            table.insert(parts, string.format("%d=%s(0x%08X)", s, (if hn ~= 0 then lookup[hn] else nil) or "?", hn))
            if #parts == 6 or s == unlocked - 1 then
                vise.log("ViceWaves wheel: vagas originais " .. table.concat(parts, " "))
                table.clear(parts)
            end
        end
    end
    for i, pick in ipairs(wheel_picks) do
        local st = pick.st
        local tile_idx = pick.tile_idx
        local slot = wheel_slot_at(i)
        -- Sem mexer na tabela do jogo (so nome + capa), todas as vagas entram na mesma passada.
        if wheel_by_slot[slot] == nil and not wheel_slot_refused[slot] then
            if slot >= WHEEL_PUBLISH_MIN_SLOT then
                -- So interessa quando a vaga mexe na tabela do jogo (se cair, o log mostra qual foi).
                vise.log(string.format("ViceWaves wheel: tentando vaga %d com '%s' (%d de %d)", slot, st.name, i, #wheel_picks))
            end
            local ok_h, stock_hash = pcall(vise.native.call, "AUDIO::GET_RADIO_STATION_NAME", "i32->u32", slot)
            local hash_num = if ok_h and type(stock_hash) == "number" then stock_hash else 0
            local stock_name = if hash_num ~= 0 then lookup[hash_num] else nil

            -- Update fixed wheel slot `vw_slot_<i>` in-place via `picture_rgba` (fallback: `picture_load`)
            local pic_key = load_wheel_pic(g, i, tile_idx)

            local ok_add, id_or_false, add_err
            if slot >= WHEEL_PUBLISH_MIN_SLOT then
                ok_add, id_or_false, add_err = pcall(g.radio.station_add, st.name, pic_key)
            else
                -- So nome e capa: a radio original continua na tabela do jogo (id 0 = nao publicada).
                ok_add, id_or_false, add_err = hash_num ~= 0 and stock_name ~= nil, 0, "vaga sem nome conhecido"
            end
            if ok_add and type(id_or_false) == "number" then
                registered_any = true
                added_this_pass = true
                local bound_pic = false
                if pic_key ~= nil and stock_name ~= nil and type(g.picture_bind) == "function" then
                    bound_pic = bind_wheel_picture(g, stock_name, pic_key)
                end

                local relabeled = false
                if hash_num ~= 0 then
                    local ok_lbl, lbl_res = pcall(
                        vise.native.call,
                        "VISE::_SET_TEXT_LABEL",
                        "u32,buf->b",
                        hash_num,
                        make_nul_buf(st.name)
                    )
                    relabeled = ok_lbl and lbl_res == true
                end

                local binding: WheelSlotBinding = {
                    slot = slot,
                    wheel_pos = i,
                    station_id = st.id,
                    station_name = st.name,
                    stock_hash = hash_num,
                    stock_name = stock_name,
                    vise_id = id_or_false,
                    pic_key = pic_key,
                }
                wheel_by_slot[slot] = binding
                if hash_num ~= 0 then
                    wheel_by_hash[hash_num] = binding
                end
                if wheel_rebuild_on_foot then
                    local done_n = 0
                    for _, _b in pairs(wheel_by_slot) do
                        done_n += 1
                    end
                    emit_cmd({
                        action = "show_toast",
                        title = "Carregando radios do mod",
                        subtitle = string.format("%s  (%d de %d)", st.name, done_n, #wheel_picks),
                        accent = "#38bdf8",
                        progress = done_n / math.max(1, #wheel_picks),
                    })
                end
                vise.log(string.format(
                    "ViceWaves wheel: [slot %d] '%s' -> id=%d hash=0x%08X stock=%s tile=%s label=%s",
                    slot,
                    st.name,
                    id_or_false,
                    hash_num,
                    stock_name or "?",
                    tostring(bound_pic),
                    tostring(relabeled)
                ))
            else
                wheel_slot_refused[slot] = true
                vise.log(string.format(
                    "ViceWaves wheel: [slot %d] '%s' recusado: %s",
                    slot,
                    st.name,
                    tostring(if ok_add then add_err else id_or_false)
                ))
            end
        end
    end

    if added_this_pass then
        local pending = 0
        for i, _ in ipairs(wheel_picks) do
            local sl = wheel_slot_at(i)
            if wheel_by_slot[sl] == nil and not wheel_slot_refused[sl] then
                pending += 1
            end
        end
        if pending > 0 then
            wheel_retry_timer = 1.0
            return
        end
    end
    for _, _b in pairs(wheel_by_slot) do
        registered_any = true
        break
    end

    if registered_any then
        wheel_setup_done = true
        if wheel_rebuild_on_foot then
            wheel_rebuild_on_foot = false
            vise.storage.set("wheel_reload_toast", false)
            emit_cmd({
                action = "show_toast",
                title = "Radios do mod prontas",
                subtitle = "Ja estao na roda de radio",
                accent = "#22c55e",
                progress = 1.0,
            })
        end
        local wheel_hashes: { number } = {}
        for _, b in pairs(wheel_by_slot) do
            if b.stock_hash ~= 0 then
                table.insert(wheel_hashes, b.stock_hash)
            end
        end
        if #wheel_hashes > 0 then
            emit_cmd({ action = "set_wheel_meta", hashes = wheel_hashes })
        end
        emit_ui_state()
    end
end

local function save_wheel_slots()
    local list: { string } = {}
    for i = 1, MAX_WHEEL_STATIONS do
        local b = wheel_by_slot[wheel_slot_at(i)]
        if b ~= nil then
            table.insert(list, b.station_id)
        end
    end
    if state.wheel_mode == "todas" then
        -- Lista propria: gravar as 16 em "wheel_slots" trocava as 4 escolhidas do modo "quatro".
        vise.storage.set("wheel_slots_todas", list)
        return
    end
    local prev = vise.storage.get("wheel_slots")
    if type(prev) == "table" and #prev > #list and type(vise.storage.get("wheel_slots_todas")) ~= "table" then
        -- lista antiga de 16 (versoes ate a 0.7.4): guarda para o modo "todas"
        vise.storage.set("wheel_slots_todas", prev)
    end
    vise.storage.set("wheel_slots", list)
end

local function station_index_zero_based(station_id: string): number
    for idx, st in ipairs(state.stations) do
        if st.id == station_id then
            return idx - 1
        end
    end
    return 0
end

local function apply_binding_visuals(g: any, binding: WheelSlotBinding, st: StationSummary)
    binding.station_id = st.id
    binding.station_name = st.name
    binding.pic_key = nil

    local pic_key = load_wheel_pic(g, binding.wheel_pos, station_index_zero_based(st.id))
    if pic_key ~= nil then
        binding.pic_key = pic_key
        if binding.stock_name ~= nil and type(g.picture_bind) == "function" then
            bind_wheel_picture(g, binding.stock_name, pic_key)
        end
        if binding.vise_id > 0 and type(g.radio) == "table" and type(g.radio.tile_set) == "function" then
            pcall(g.radio.tile_set, binding.vise_id, pic_key)
        end
    else
        -- falhou agora (memoria/leitura): o vigia de capas tenta de novo em vez de ficar sem capa
        Guard.pic_retry_left = math.max(Guard.pic_retry_left or 0, 10)
        Guard.pic_retry_timer = 1.0
    end
    if binding.stock_hash ~= 0 then
        pcall(vise.native.call, "VISE::_SET_TEXT_LABEL", "u32,buf->b", binding.stock_hash, make_nul_buf(st.name))
    end
end

local function assign_station_to_wheel_slot(slot_num: number, st: StationSummary)
    local slot = wheel_slot_at(slot_num)
    local binding = wheel_by_slot[slot]
    local g: any = (vise :: any).gameui
    if not mod_enabled then
        -- Disabled mod never registers the car wheel, so slots 1-4 cannot exist yet.
        emit_cmd({
            action = "show_toast",
            title = "ViceWaves esta DESATIVADO",
            subtitle = "Aperte L para ligar",
            accent = "#f59e0b",
        })
        return
    end
    if state.wheel_mode == "mundo" then
        emit_cmd({
            action = "show_toast",
            title = "Aqui a lista e fixa",
            subtitle = "Aperte Q ate 4 radios para escolher",
            accent = "#ef4444",
        })
        return
    end
    if slot_num > MAX_WHEEL_STATIONS then
        emit_cmd({
            action = "show_toast",
            title = "O carro esta com as radios do jogo",
            subtitle = "Aperte Q ate 4 radios para escolher",
            accent = "#94a3b8",
        })
        return
    end
    if not wheel_setup_done or binding == nil or type(g) ~= "table" or not g.available() then
        emit_cmd({
            action = "show_toast",
            title = "Roda Nativa Indisponível",
            subtitle = "Entre no jogo / carro primeiro para carregar os 4 slots",
            accent = "#f59e0b",
        })
        return
    end

    local old_id = binding.station_id
    if old_id == st.id then
        emit_cmd({
            action = "show_toast",
            title = string.format("Slot %d já está com %s", slot_num, st.name),
            subtitle = "Carro e caixinha prontos!",
            accent = st.accent,
        })
        return
    end

    local old_st = find_station_by_id(old_id)
    for other_slot, other_b in pairs(wheel_by_slot) do
        if other_slot ~= slot and other_b.station_id == st.id and old_st ~= nil then
            apply_binding_visuals(g, other_b, old_st)
            break
        end
    end

    apply_binding_visuals(g, binding, st)
    save_wheel_slots()
    pending_wheel_key = ""
    emit_ui_state()

    if state.active_station == old_id and (wheel_owned or world_radio_owned or personal_headphones_owned) then
        last_wheel_station = st.id
        request_select_station(st.id)
    end

    vise.log(string.format(
        "ViceWaves wheel swap: [slot %d -> #%d] '%s' -> '%s'",
        slot,
        slot_num,
        old_id,
        st.id
    ))
    emit_cmd({
        action = "show_toast",
        title = string.format("Slot %d da Rádio [%d]", slot_num, slot_num),
        subtitle = st.name .. " • Atualizado no carro e caixinha!",
        accent = st.accent,
    })
end

-- ---------------------------------------------------------------------------
-- 3D World Spatial Audio Helpers (tick thread ONLY — binary-verified 1.0.2.1)
-- ---------------------------------------------------------------------------

local function get_player_ped_coords(): (string?, boolean, number, number, number, number)
    local ok_ped, ped = pcall(vise.native.call, "PLAYER::GET_PLAYER_PED", "i32->h", 0)
    if not ok_ped or not vise.native.handle_valid(ped) then
        return nil, false, 0.0, 0.0, 0.0, 0
    end
    local ok_pos, px, py, pz = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", ped, true)
    if not ok_pos or type(px) ~= "number" then
        return ped, false, 0.0, 0.0, 0.0, 0
    end
    local interior_id = 0
    local ok_int, int_val = pcall(vise.native.call, "INTERIOR::GET_INTERIOR_FROM_ENTITY", "h->i32", ped)
    if ok_int and type(int_val) == "number" and int_val > 0 then
        interior_id = int_val
    end
    return ped, true, px, py, pz, interior_id
end

local function get_entity_interior(h: string): number
    local ok_i, iv = pcall(vise.native.call, "INTERIOR::GET_INTERIOR_FROM_ENTITY", "h->i32", h)
    if ok_i and type(iv) == "number" and iv > 0 then
        return iv
    end
    return 0
end

local function get_entity_room_key(h: string?): number
    if h == nil or not vise.native.handle_valid(h) then
        return 0
    end
    local ok_r, rv = pcall(vise.native.call, "INTERIOR::GET_ROOM_KEY_FROM_ENTITY", "h->u32", h)
    if ok_r and type(rv) == "number" and rv ~= 0 then
        return rv
    end
    return 0
end

-- Obstaculo entre o ouvido e a fonte (parede, carro, poste): teste de linha de visao do jogo,
-- assincrono (resultado chega em ate alguns ticks) e no maximo ~4 por segundo por fonte.
-- Se qualquer chamada falhar, a checagem desliga sozinha e o som fica como antes.
local compute_spatial_3d
do -- bloco fechado: as variaveis daqui nao contam no limite de 200 do Luau
local OCCLUSION_PROBE_SECS = 0.25
local occlusion_failed = false
type OccState = { probe: number?, next_at: number, blocked: boolean, amount: number }
local occlusion: { [string]: OccState } = {}
-- Relogio do proprio jogo em segundos (o Luau do VISE nao tem relogio de sistema).
local function occlusion_now(): number
    local ok, ms = pcall(vise.native.call, "MISC::GET_GAME_TIMER", "->i32")
    if ok and type(ms) == "number" then
        return ms / 1000
    end
    return 0
end

local function occlusion_amount(key: string, lx: number, ly: number, lz: number, sx: number, sy: number, sz: number, ignore: string?, dt: number): number
    if occlusion_failed then
        return 0.0
    end
    local st = occlusion[key]
    if st == nil then
        st = { probe = nil, next_at = 0.0, blocked = false, amount = 0.0 }
        occlusion[key] = st
    end
    if st.probe ~= nil then
        local hit_b = buffer.create(8)
        local end_b = buffer.create(32)
        local nrm_b = buffer.create(32)
        local ent_b = buffer.create(16)
        local ok_r, status = pcall(vise.native.call, "SHAPETEST::GET_SHAPE_TEST_RESULT", "i32,buf,buf,buf,buf->i32", st.probe, hit_b, end_b, nrm_b, ent_b)
        if not ok_r then
            occlusion_failed = true
            vise.log("ViceWaves: teste de obstaculo indisponivel; som 3D segue sem ele")
            return 0.0
        end
        if status == 2 then
            st.blocked = buffer.readu32(hit_b, 0) ~= 0
            st.probe = nil
        elseif status ~= 1 then
            st.probe = nil
        end
    elseif occlusion_now() >= st.next_at then
        st.next_at = occlusion_now() + OCCLUSION_PROBE_SECS
        -- 1 mundo + 2 veiculos + 16 objetos; ignora a propria fonte (o carro que toca)
        local ok_s, h
        if ignore ~= nil and vise.native.handle_valid(ignore) then
            ok_s, h = pcall(vise.native.call, "SHAPETEST::START_SHAPE_TEST_LOS_PROBE", "v3,v3,i32,h,i32->i32", lx, ly, lz, sx, sy, sz + 0.6, 19, ignore, 7)
        else
            ok_s, h = pcall(vise.native.call, "SHAPETEST::START_SHAPE_TEST_LOS_PROBE", "v3,v3,i32,i32,i32->i32", lx, ly, lz, sx, sy, sz + 0.6, 19, 0, 7)
        end
        if not ok_s or type(h) ~= "number" then
            occlusion_failed = true
            vise.log("ViceWaves: teste de obstaculo indisponivel; som 3D segue sem ele")
            return 0.0
        end
        if h ~= 0 then
            st.probe = h
        end
    end
    -- transicao suave (~0,4 s) para nao "piscar" quando algo passa na frente
    local target = if st.blocked then 1.0 else 0.0
    st.amount += (target - st.amount) * clamp(dt * 2.5, 0.0, 1.0)
    return st.amount
end

local function occlusion_forget(key: string)
    occlusion[key] = nil
end

-- Som 3D no estilo do jogo:
--   * ouvido num ponto entre o personagem e a camera (girar a camera quase nao muda o volume);
--   * cheio perto, queda rapida e um rabo baixinho ate sumir no alcance maximo;
--   * quanto mais longe, mais o ar come os agudos (gradual);
--   * `occ_key` liga o teste de obstaculo: parede/carro no meio abafa e abaixa.
-- Note: GTA VI 1.0.2.1 `CAMERA::GET_GAMEPLAY_CAM_ROT(2)` returns Euler angles in RADIANS.
local LISTENER_CAM_BLEND = 0.35
function compute_spatial_3d(
    sx: number,
    sy: number,
    sz: number,
    px: number,
    py: number,
    pz: number,
    full_radius: number,
    max_range: number,
    max_muffle: number,
    occ_key: string?,
    occ_ignore: string?,
    dt: number?
): (number, number, number, number)
    local lx, ly, lz = px, py, pz + 0.65
    local ok_c, cx, cy, cz = pcall(vise.native.call, "CAMERA::GET_GAMEPLAY_CAM_COORD", "->v3")
    if ok_c and type(cx) == "number" then
        local b = LISTENER_CAM_BLEND
        lx = lx + (cx - lx) * b
        ly = ly + (cy - ly) * b
        lz = lz + (cz - lz) * b
    end

    local dx = sx - lx
    local dy = sy - ly
    local dz = sz - lz
    local dist = math.sqrt(dx * dx + dy * dy + dz * dz)
    if dist >= max_range then
        if occ_key ~= nil then
            occlusion_forget(occ_key)
        end
        return dist, 0.0, 0.0, max_muffle
    end

    -- Curva do jogo: 1/(1 + r/rolloff) depois do raio cheio, e um fade final nos ultimos 30%.
    local span = math.max(1.0, max_range - full_radius)
    local rel = math.max(0.0, dist - full_radius)
    local rolloff = span * 0.22
    local gain = 1.0 / (1.0 + rel / rolloff)
    local edge = clamp((max_range - dist) / (span * 0.30), 0.0, 1.0)
    gain = gain * (edge * edge * (3.0 - 2.0 * edge))
    local norm = clamp(rel / span, 0.0, 1.0)
    local muffle = clamp((norm ^ 0.7) * max_muffle, 0.0, 0.90)

    local pan = 0.0
    local ok_r, _rx, _ry, yaw_rad = pcall(vise.native.call, "CAMERA::GET_GAMEPLAY_CAM_ROT", "i32->v3", 2)
    if ok_r and type(yaw_rad) == "number" then
        local horiz = math.sqrt(dx * dx + dy * dy)
        if horiz > 0.35 then
            local right_x = math.cos(yaw_rad)
            local right_y = math.sin(yaw_rad)
            local raw_pan = (dx * right_x + dy * right_y) / horiz
            local near_blend = clamp(dist / 1.4, 0.45, 1.0)
            pan = clamp(raw_pan * 0.85 * near_blend, -0.9, 0.9)
        end
    end

    if occ_key ~= nil then
        local occ = occlusion_amount(occ_key, lx, ly, lz, sx, sy, sz, occ_ignore, dt or 0.016)
        if occ > 0.001 then
            muffle = clamp(muffle + occ * 0.30, 0.0, 0.94)
            gain = gain * (1.0 - occ * 0.40)
        end
    end

    return dist, gain, pan, muffle
end
end

local function find_default_club_station(): StationSummary?
    for _, st in ipairs(state.stations) do
        if st.club then
            return st
        end
    end
    return state.stations[1]
end

local function collect_active_script_hashes(): { number }
    local hashes: { number } = {}
    local seen: { [number]: boolean } = {}
    local ok_r = pcall(vise.native.call, "SCRIPT::SCRIPT_THREAD_ITERATOR_RESET", "->")
    if not ok_r then
        return hashes
    end
    for _ = 1, 256 do
        local ok_n, tid = pcall(vise.native.call, "SCRIPT::SCRIPT_THREAD_ITERATOR_GET_NEXT_THREAD_ID", "->u32")
        if not ok_n or type(tid) ~= "number" or tid == 0 then
            break
        end
        local ok_h, h = pcall(vise.native.call, "SCRIPT::GET_NAME_OF_SCRIPT_WITH_THIS_ID", "u32->u32", tid)
        if ok_h and type(h) == "number" and h ~= 0 and not seen[h] then
            seen[h] = true
            table.insert(hashes, h)
            if #hashes >= 48 then
                break
            end
        end
    end
    return hashes
end

local function is_mission_script_active(target_name: string?): boolean
    if type(target_name) ~= "string" then
        return true
    end
    local trimmed = string.match(target_name, "^%s*(.-)%s*$") or ""
    if trimmed == "" then
        return true
    end
    local want = string.lower(trimmed)
    if want == "any" or want == "mission" or want == "*" then
        return state.mission_active == true
    end

    local hex_str = string.match(want, "^0x([0-9a-f]+)$") or string.match(want, "^([0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f])$")
    local want_hex = if hex_str ~= nil then tonumber(hex_str, 16) else nil
    local want_hash_low = vise.joaat(want)
    local want_hash_raw = vise.joaat(trimmed)

    local ok_r = pcall(vise.native.call, "SCRIPT::SCRIPT_THREAD_ITERATOR_RESET", "->")
    if not ok_r then
        return false
    end
    for _ = 1, 256 do
        local ok_n, tid = pcall(vise.native.call, "SCRIPT::SCRIPT_THREAD_ITERATOR_GET_NEXT_THREAD_ID", "->u32")
        if not ok_n or type(tid) ~= "number" or tid == 0 then
            break
        end
        local ok_h, shash = pcall(vise.native.call, "SCRIPT::GET_NAME_OF_SCRIPT_WITH_THIS_ID", "u32->u32", tid)
        if ok_h and type(shash) == "number" and shash ~= 0 then
            if (want_hex ~= nil and shash == want_hex) or shash == want_hash_low or shash == want_hash_raw then
                return true
            end
        end
    end
    return false
end

local DAY_ALIASES: { [string]: number } = {
    dom = 0, domingo = 0, sun = 0, sunday = 0,
    seg = 1, segunda = 1, mon = 1, monday = 1,
    ter = 2, terca = 2, tue = 2, tuesday = 2,
    qua = 3, quarta = 3, wed = 3, wednesday = 3,
    qui = 4, quinta = 4, thu = 4, thursday = 4,
    sex = 5, sexta = 5, fri = 5, friday = 5,
    sab = 6, sabado = 6, sat = 6, saturday = 6,
}

local function day_matches_schedule(days: { any }?, cur_day: number?): boolean
    if days == nil or #days == 0 or cur_day == nil then
        return true
    end
    for _, entry in ipairs(days) do
        if type(entry) == "number" then
            if math.floor(entry) == cur_day then
                return true
            end
        elseif type(entry) == "string" then
            local k = string.lower(string.match(entry, "^%s*(.-)%s*$") or "")
            if k == "semana" or k == "weekday" or k == "weekdays" then
                if cur_day >= 1 and cur_day <= 5 then
                    return true
                end
            elseif k == "fim_de_semana" or k == "fimdesemana" or k == "fds" or k == "weekend" then
                if cur_day == 0 or cur_day == 6 then
                    return true
                end
            elseif DAY_ALIASES[k] == cur_day then
                return true
            elseif tonumber(k) ~= nil and math.floor(tonumber(k) :: number) == cur_day then
                return true
            end
        end
    end
    return false
end

local function club_zone_key(c: SavedClubZone): string
    return string.format("%d:%.1f:%.1f", c.interior_id or 0, c.x, c.y)
end

local function club_offset_mins(ckey: string): number
    local h = vise.joaat(ckey)
    return ((h % 97) * 1.37)
end

-- Estacao que serve para a boate: do mod (nunca radio ao vivo) e com musica na pasta. Quem nao
-- baixou uma das estacoes do horario ficava com a boate muda nesse horario.
local function club_station_playable(id: string): boolean
    if #state.stations == 0 then
        return true -- lista ainda nao chegou do plugin
    end
    for _, st in ipairs(state.stations) do
        if st.id == id then
            return st.is_live ~= true and st.track_count > 0 -- ao vivo conta como 1 faixa
        end
    end
    return false
end

local function resolve_club_station_id(c: SavedClubZone, ckey: string): string
    local m_st = c.mission_station_id
    if type(m_st) == "string" and m_st ~= "" and club_station_playable(m_st) then
        local m_target = if type(c.mission_script) == "string" and c.mission_script ~= ""
            then c.mission_script
            else "any"
        if is_mission_script_active(m_target) then
            return m_st
        end
    end

    if type(c.schedule) == "table" and #c.schedule > 0 then
        local ok_h, h = pcall(vise.native.call, "CLOCK::GET_CLOCK_HOURS", "->i32")
        local ok_d, dow = pcall(vise.native.call, "CLOCK::GET_CLOCK_DAY_OF_WEEK", "->i32")
        local cur_day: number? = if ok_d and type(dow) == "number" then dow else nil
        if ok_h and type(h) == "number" then
            for _, slot in ipairs(c.schedule) do
                if type(slot) == "table" and type(slot.station_id) == "string" and club_station_playable(slot.station_id) then
                    if day_matches_schedule(slot.days, cur_day) then
                        local sh = tonumber(slot.start_hour) or 0
                        local eh = tonumber(slot.end_hour) or 0
                        local in_window = if sh <= eh then (h >= sh and h < eh) else (h >= sh or h < eh)
                        if in_window then
                            return slot.station_id
                        end
                    end
                end
            end
        end
    end

    if type(c.rotation) == "table" and #c.rotation > 0 then
        local total_mins = 0.0
        for _, rb in ipairs(c.rotation) do
            if club_station_playable(rb.station_id) and rb.mins > 0.0 then
                total_mins += rb.mins
            end
        end
        if total_mins > 0.0 then
            local pos_m = ((ui_pulse_time / 60.0) + club_offset_mins(ckey)) % total_mins
            local acc = 0.0
            for _, rb in ipairs(c.rotation) do
                if club_station_playable(rb.station_id) and rb.mins > 0.0 then
                    acc += rb.mins
                    if pos_m < acc then
                        return rb.station_id
                    end
                end
            end
        end
    end

    if not club_station_playable(c.station_id) then
        for _, st in ipairs(state.stations) do
            if st.club and not st.is_live and st.track_count > 0 then
                return st.id
            end
        end
    end
    return c.station_id
end

-- Rockstar-style automatic Voice / NPC Interaction / Cutscene Ducking.
-- Keeps spoken dialogue crystal clear without abrupt volume pumping between lines.
-- Alguem no carro do jogador (Lucia no banco do passageiro, parceiro de missao) esta falando?
-- Pergunta banco por banco: fala solta e fala de conversa de missao. Checado ~8x por segundo.
local function vehicle_occupant_speaking(dt: number, ped: string?, veh: string?): (boolean, string)
    passenger_speech_timer -= dt
    if passenger_speech_timer > 0.0 then
        return passenger_speech_cached, passenger_speech_source
    end
    passenger_speech_timer = 0.12
    passenger_speech_cached = false
    passenger_speech_source = ""
    if veh == nil or not vise.native.handle_valid(veh) then
        return false, ""
    end
    local max_pass = 3
    local ok_m, m = pcall(vise.native.call, "VEHICLE::GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS", "h->i32", veh)
    if ok_m and type(m) == "number" and m >= 0 then
        max_pass = math.min(math.floor(m), 6)
    end
    local conv_playing = false
    local ok_cv, cv = pcall(vise.native.call, "AUDIO::_IS_ANY_SCRIPTED_CONVERSATION_PLAYING", "b->b", false)
    if ok_cv and cv == true then
        conv_playing = true
    end
    for seat = -1, max_pass - 1 do
        local ok_p, occ = pcall(vise.native.call, "VEHICLE::GET_PED_IN_VEHICLE_SEAT", "h,i32,b->h", veh, seat, false)
        if ok_p and occ ~= nil and occ ~= ped and vise.native.handle_valid(occ) then
            local ok_s, sp = pcall(vise.native.call, "AUDIO::IS_ANY_SPEECH_PLAYING", "h->b", occ)
            if ok_s and sp == true then
                passenger_speech_cached = true
                passenger_speech_source = "passageiro banco " .. tostring(seat)
                break
            end
            if conv_playing then
                local ok_c, in_conv = pcall(vise.native.call, "AUDIO::_IS_PED_IN_ANY_CONVERSATION", "h,b->b", occ, false)
                if ok_c and in_conv == true then
                    passenger_speech_cached = true
                    passenger_speech_source = "conversa de missao (banco " .. tostring(seat) .. ")"
                    break
                end
            end
        end
    end
    return passenger_speech_cached, passenger_speech_source
end

-- Pessoas falando na rua (abordagem policial, briga, vendedor, morador reclamando...).
-- GET_PED_NEARBY_PEDS escreve em out[0] um ponteiro para um array de script: contagem u32 em
-- +0x08, referencias de 16 bytes a partir de +0x28 (VISE docs/re-deep/entity-lifecycle). O
-- array some no proximo wait, entao tudo e lido no mesmo tick. Devolve a distancia da pessoa
-- falando mais perto (ou nil).
local NEARBY_SPEECH_SCAN_SECS = 0.25
-- Alcance da leitura de eventos (o jogo lista pessoas ate ~50 m). Abaixar sozinho so vale perto;
-- de longe, quem decide e o jogador, com o foco do jogo (L3 + R3).
local NEARBY_SPEECH_MAX_DIST = 40.0
local STREET_AUTO_FAR_FOOT = 12.0
local STREET_AUTO_FAR_CAR = 8.0
local nearby_speech_timer = 0.0
local nearby_speech_dist: number? = nil
local nearby_speech_scripted = false
local nearby_speech_failed = false
local function read_u64_addr(b: buffer, off: number): number
    return buffer.readu32(b, off + 4) * 4294967296 + buffer.readu32(b, off)
end
-- Devolve (distancia, e_evento). Evento = fala de script (evento de rua, cena, missao):
-- conta a ate 26 m. Fala ambiente (pedestre resmungando, esbarrao) so conta bem perto.
local AMBIENT_SPEECH_MAX_DIST = 5.0

-- Som de um carro com radio ligado ouvido de FORA (antes: 26 m, 42% do volume, quase sem filtro).
local CAR_EXTERIOR_RANGE = 16.0
local CAR_EXTERIOR_GAIN = 0.20
local CAR_EXTERIOR_MUFFLE = 0.62 -- corta acima de ~1,6 kHz: sobra o grave abafado da lataria
local function nearby_ped_speech(dt: number, ped: string?): (number?, boolean)
    if nearby_speech_failed or ped == nil or not vise.native.handle_valid(ped) then
        return nil, false
    end
    nearby_speech_timer -= dt
    if nearby_speech_timer > 0 then
        return nearby_speech_dist, nearby_speech_scripted
    end
    nearby_speech_timer = NEARBY_SPEECH_SCAN_SECS
    nearby_speech_dist = nil
    nearby_speech_scripted = false

    local out = buffer.create(16)
    local ok_n = pcall(vise.native.call, "PED::GET_PED_NEARBY_PEDS", "h,buf,i32->i32", ped, out, -1)
    if not ok_n then
        nearby_speech_failed = true
        vise.log("ViceWaves rua: GET_PED_NEARBY_PEDS falhou; deteccao de falas na rua desligada")
        return nil, false
    end
    local arr = read_u64_addr(out, 0)
    if arr == 0 then
        return nil, false
    end
    local head = vise.memory.read(arr, 0x28)
    if head == nil then
        return nil, false
    end
    local count = math.min(buffer.readu32(head, 0x08), 32)
    if count <= 0 then
        return nil, false
    end
    local refs = vise.memory.read(arr + 0x28, count * 16)
    if refs == nil then
        return nil, false
    end
    local ok_pp, px, py, pz = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", ped, true)
    if not ok_pp or type(px) ~= "number" then
        return nil, false
    end
    local ped_int = get_entity_interior(ped)
    local best: number? = nil
    local best_event = false
    for i = 0, count - 1 do
        local h = buffer.readstring(refs, i * 16, 16)
        if h ~= ped and vise.native.handle_valid(h) and get_entity_interior(h) == ped_int then
            local ok_s, sp = pcall(vise.native.call, "AUDIO::IS_ANY_SPEECH_PLAYING", "h->b", h)
            if ok_s and sp == true then
                local ok_c, x, y, z = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", h, true)
                if ok_c and type(x) == "number" then
                    local dx, dy, dz = x - px, y - py, z - pz
                    local d = math.sqrt(dx * dx + dy * dy + dz * dz)
                    local ok_sc, scripted = pcall(vise.native.call, "AUDIO::IS_SCRIPTED_SPEECH_PLAYING", "h->b", h)
                    local is_event = ok_sc and scripted == true
                    local limit = if is_event then NEARBY_SPEECH_MAX_DIST else AMBIENT_SPEECH_MAX_DIST
                    if d <= limit then
                        -- evento ganha da fala ambiente mesmo um pouco mais longe
                        if best == nil or (is_event and not best_event) or (is_event == best_event and d < best) then
                            best = d
                            best_event = is_event
                        end
                    end
                end
            end
        end
    end
    nearby_speech_dist = best
    nearby_speech_scripted = best_event
    return best, best_event
end

-- Quanto a radio abaixa por uma pessoa falando a `d` metros. Curva suave (sem degrau): perto
-- quase como conversa no carro, longe so um respiro. Dentro do carro a lataria ja abafa a rua,
-- entao a mesma distancia abaixa menos.
local function street_speech_duck(d: number, inside_car: boolean): number
    local near, far = 2.5, STREET_AUTO_FAR_FOOT
    local strongest = 0.45
    if inside_car then
        far = STREET_AUTO_FAR_CAR
        strongest = 0.62
    end
    if d >= far then
        return 1.0
    end
    local t = math.clamp((d - near) / (far - near), 0.0, 1.0)
    t = t * t * (3.0 - 2.0 * t)
    return strongest + (1.0 - strongest) * t
end

local function compute_dialogue_duck(dt: number, ped: string?, veh: string?): number
    local target = 1.0
    local hold_req = 0.0
    local speech_source = ""

    -- Voz de verdade agora (jogador, quem esta no carro ou alguem falando perto). Os avisos de
    -- "cena" e "conversa de missao" do jogo podem ficar presos ligados sem ninguem falando: eles
    -- so abaixam a musica se houve voz real nos ultimos 8 s (pausa normal entre falas).
    local occ_speaking, occ_source = vehicle_occupant_speaking(dt, ped, veh)
    local street_d, street_event = nearby_ped_speech(dt, ped)
    local player_voice = false
    if ped ~= nil and vise.native.handle_valid(ped) then
        local ok_pv, pv = pcall(vise.native.call, "AUDIO::IS_ANY_SPEECH_PLAYING", "h->b", ped)
        player_voice = ok_pv and pv == true
    end
    if occ_speaking or player_voice or (street_d ~= nil and street_d <= 25.0) then
        voice_quiet_secs = 0.0
    else
        voice_quiet_secs += dt
    end
    -- Quanto tempo de silencio ainda conta como "pausa entre falas". Antes era 8 s fixos: acabada a
    -- conversa, o aviso de "conversa" do jogo costuma ficar ligado e a musica demorava ~10 s para
    -- voltar. Agora: dirigindo (indo embora) 1,5 s; parado/andando 3,5 s, o bastante para o som nao
    -- subir e descer entre uma frase e outra.
    local moving_away = false
    if veh ~= nil then
        local ok_mv, mv = pcall(vise.native.call, "ENTITY::GET_ENTITY_SPEED", "h->f32", veh)
        moving_away = ok_mv and type(mv) == "number" and mv > 7.0
    end
    local voice_recent = voice_quiet_secs < (if moving_away then 1.5 else 3.5)

    -- O aviso de "cena" vale assim que a camera de gameplay realmente saiu (mesmo no inicio mudo
    -- ou em carro em movimento durante a cutscene).
    local ok_cs, cs_on = pcall(vise.native.call, "ANIMSCENE::_IS_CUTSCENE_PLAYING", "->b")
    local ok_gc, gc_on = pcall(vise.native.call, "CAMERA::IS_GAMEPLAY_CAM_RENDERING", "->b")
    local cam_not_gameplay = ok_gc and gc_on == false
    local cs_real = ok_cs and cs_on == true and cam_not_gameplay
    if cs_real then
        cutscene_flag_secs += dt
        if cutscene_flag_secs > 90.0 then
            cs_real = false
        end
    else
        cutscene_flag_secs = 0.0
    end
    if cs_real then
        target = math.min(target, 0.10)
        hold_req = math.max(hold_req, 1.0)
        speech_source = "cena"
    end

    if occ_speaking then
        target = math.min(target, 0.34)
        hold_req = math.max(hold_req, 1.0)
        if speech_source == "" then
            speech_source = occ_source
        end
    end

    -- Foco do jogo (L3 + R3): o jogador escolheu ouvir algo ou interagir.
    local ok_fc, focusing = pcall(vise.native.call, "PLAYER::_IS_PLAYER_INTERACTIVE_FOCUSING", "b->b", false)
    local player_focusing = ok_fc and focusing == true

    -- Ligacao de celular direta (VISE gameui.phone.call_state): abaixa na hora ao atender/tocar,
    -- tanto em radio offline quanto em Radio Ao Vivo.
    local g_ph: any = (vise :: any).gameui
    if type(g_ph) == "table" and type(g_ph.phone) == "table" and type(g_ph.phone.call_state) == "function" then
        local ok_cs, cs = pcall(g_ph.phone.call_state)
        if ok_cs and type(cs) == "table" then
            if cs.is_on_call == true or cs.state == "connected" then
                target = math.min(target, 0.06)
                hold_req = math.max(hold_req, 0.50)
                if speech_source == "" then
                    speech_source = "ligacao no celular"
                end
            elseif cs.state == "ringing" then
                target = math.min(target, 0.35)
                hold_req = math.max(hold_req, 0.35)
                if speech_source == "" then
                    speech_source = "celular tocando"
                end
            end
        end
    end

    if ped ~= nil and vise.native.handle_valid(ped) then
        local ok_pc, ped_in_conv = pcall(vise.native.call, "AUDIO::_IS_PED_IN_ANY_CONVERSATION", "h,b->b", ped, false)
        if ok_pc and ped_in_conv == true then
            local ok_cv, conv_on = pcall(vise.native.call, "AUDIO::_IS_ANY_SCRIPTED_CONVERSATION_PLAYING", "b->b", false)
            if ok_cv and conv_on == true then
                -- Ligacao/conversa direta com o jogador: abaixa na hora em que atende
                -- (nao espera voce responder primeiro, pois quem liga fala antes!).
                target = math.min(target, 0.15)
                hold_req = math.max(hold_req, 0.35)
                if speech_source == "" then
                    speech_source = "conversa de missao (jogador)"
                end
            end
        end

        -- So abaixa por interacao com NPC quando o jogador realmente apertou o botao de foco/interagir
        -- ou entrou em conversa de missao (esbarrar sem querer nao abaixa o som!).
        local ok_ie, inter_ent = pcall(vise.native.call, "PED::_GET_ENTITY_PED_IS_INTERACTING_WITH", "h->h", ped)
        if (player_focusing or (ok_pc and ped_in_conv == true)) and ok_ie and vise.native.handle_valid(inter_ent) then
            target = math.min(target, 0.48)
            hold_req = math.max(hold_req, 0.90)
            local ok_is, inter_sp = pcall(vise.native.call, "AUDIO::IS_ANY_SPEECH_PLAYING", "h->b", inter_ent)
            if ok_is and inter_sp == true then
                target = math.min(target, 0.36)
                hold_req = math.max(hold_req, 1.0)
                if speech_source == "" then
                    speech_source = "pessoa com quem interage"
                end
            end
        end
    end

    if player_focusing then
        target = math.min(target, if street_d ~= nil then 0.32 else 0.5)
        -- soltou o foco, a musica volta logo (so o tempo da rampa suave)
        hold_req = math.max(hold_req, 0.2)
        if speech_source == "" then
            speech_source = if street_d ~= nil
                then string.format("foco do jogador, fala a %.0f m", street_d)
                else "foco do jogador"
        end
    end
    -- Ducking limpo: nenhum NPC aleatorio, ronco ou evento de rua derruba o som sozinho.
    -- So abaixa em foco/interacao explicita do jogador, conversa direta/ligacao, passageiro ou cutscene real.


    if target < 0.99 then
        if target < dialogue_duck_mult then
            dialogue_duck_mult = target
            dialogue_duck_hold = hold_req
        else
            dialogue_duck_hold = math.max(dialogue_duck_hold, hold_req)
            if dialogue_duck_hold <= 0.15 then
                dialogue_duck_mult = target
            end
        end
    else
        if dialogue_duck_hold > 0.0 then
            dialogue_duck_hold = math.max(0.0, dialogue_duck_hold - dt)
        end
        if dialogue_duck_hold <= 0.0 then
            dialogue_duck_mult = 1.0
        end
    end

    local now_speaking = speech_source ~= ""
    if now_speaking and dialogue_active and speech_source ~= dialogue_last_source then
        dialogue_last_source = speech_source
        vise.log(string.format("ViceWaves dialogo: agora por (%s), musica em %d%%", speech_source, math.floor(target * 100 + 0.5)))
    end
    if now_speaking ~= dialogue_active then
        dialogue_active = now_speaking
        if now_speaking then
            dialogue_last_source = speech_source
            vise.log("ViceWaves dialogo: comecou (" .. speech_source .. ") - DJ em silencio")
        else
            vise.log("ViceWaves dialogo: terminou (" .. dialogue_last_source .. ")")
        end
    end

    duck_log_timer += dt
    if duck_log_timer >= 10.0 then
        duck_log_timer = 0.0
        if dialogue_duck_mult < 0.99 then
            vise.log(string.format("ViceWaves abaixando: musica em %d%% (motivo: %s)",
                math.floor(dialogue_duck_mult * 100 + 0.5), if speech_source ~= "" then speech_source else "sem nome"))
        end
    end
    return dialogue_duck_mult
end

local function toggle_club_zone_here()
    local ped, has_pos, px, py, pz, interior_id = get_player_ped_coords()
    if not has_pos then
        return
    end
    local room_key = get_entity_room_key(ped)

    -- Check if already inside/near a saved club zone -> remove it
    for i, c in ipairs(saved_clubs) do
        local dx, dy, dz = px - c.x, py - c.y, pz - c.z
        local d = math.sqrt(dx * dx + dy * dy + dz * dz)
        local live_int = c.interior_id
        if interior_id > 0 and live_int ~= interior_id then
            local ok_ci, ci = pcall(vise.native.call, "INTERIOR::GET_INTERIOR_AT_COORDS", "v3->i32", c.x, c.y, c.z)
            if ok_ci and type(ci) == "number" and ci > 0 then
                live_int = ci
            end
        end
        local same_int = (interior_id > 0 and live_int == interior_id and d <= CLUB_STAGE_RANGE)
        if same_int or d <= 24.0 then
            local removed_name = c.station_name
            -- Um B sem querer apagava a balada com todos os horarios. Agora pede para repetir.
            local del_key = string.format("%.1f:%.1f:%.1f", c.x, c.y, c.z)
            if Guard.club_del_key ~= del_key or ui_pulse_time - (Guard.club_del_at or -99.0) > 6.0 then
                Guard.club_del_key = del_key
                Guard.club_del_at = ui_pulse_time
                emit_cmd({
                    action = "show_toast",
                    title = "Remover a balada " .. (c.name or removed_name) .. "?",
                    subtitle = "Aperte B de novo para confirmar",
                    accent = "#f59e0b",
                })
                return
            end
            Guard.club_del_key = nil
            table.remove(saved_clubs, i)
            vise.storage.set("saved_clubs", saved_clubs)
            emit_cmd({
                action = "remove_club",
                x = c.x,
                y = c.y,
                z = c.z,
                interior_id = c.interior_id,
            })
            vise.log(string.format(
                "ViceWaves club removido: pos=(%.1f,%.1f,%.1f) int=%d station=%s",
                px, py, pz, interior_id, removed_name
            ))
            if active_club_station ~= nil or active_club_key ~= nil then
                active_club_station = nil
                active_club_key = nil
                club_entry_fired = false
                queued_club_station = nil
                emit_cmd({ action = "stop" })
            end
            emit_cmd({
                action = "show_toast",
                title = "Balada 3D Removida",
                subtitle = "Local desmarcado (" .. removed_name .. ")",
                accent = "#a1a1aa",
            })
            return
        end
    end

    -- Pick target station: selected card if F3 is open, otherwise default `club = true` station (`09_Balada_VIP`)
    local target: StationSummary? = nil
    if grid_open then
        local vis = visible_stations()
        target = vis[selected_idx]
    end
    if target ~= nil and target.is_live then
        target = nil -- boate nunca toca radio ao vivo: marca com a estacao de balada
    end
    if target == nil then
        target = find_default_club_station()
    end
    if target == nil then
        return
    end

    local new_club: SavedClubZone = {
        name = string.format("Balada_%d", #saved_clubs + 1),
        interior_id = interior_id,
        room_key = room_key,
        x = px,
        y = py,
        z = pz,
        station_id = target.id,
        station_name = target.name,
        range = 54.0,
        door_range = 22.0,
        reverb = 0.25,
        entry_trigger = if interior_id > 0 then "interior" else "door",
        entry_track = "",
        entry_start_secs = 0.0,
        mission_script = "",
        mission_entry_track = "",
        mission_entry_start_secs = 0.0,
        mission_station_id = "",
        schedule = {},
        rotation = {},
    }
    table.insert(saved_clubs, new_club)
    vise.storage.set("saved_clubs", saved_clubs)
    emit_cmd({ action = "upsert_club", club = new_club })
    local ok_mp, music_playing = pcall(vise.native.call, "AUDIO::AUDIO_IS_MUSIC_PLAYING", "->b")
    local ok_fg, fg_active = pcall(vise.native.call, "AUDIO::_IS_FOREGROUND_MUSIC_EVENT_ACTIVE", "->b")
    local script_hashes = collect_active_script_hashes()
    local hex_list: { string } = {}
    for _, sh in ipairs(script_hashes) do
        table.insert(hex_list, string.format("0x%08X", sh))
    end
    vise.log(string.format(
        "ViceWaves club marcado: name=%s pos=(%.1f,%.1f,%.1f) int=%d room=0x%X station=%s music=%s fg=%s mission=%s scripts=[%s]",
        tostring(new_club.name),
        px,
        py,
        pz,
        interior_id,
        room_key,
        target.id,
        tostring(ok_mp and music_playing == true),
        tostring(ok_fg and fg_active == true),
        tostring(state.mission_active),
        table.concat(hex_list, ",")
    ))
    emit_cmd({
        action = "show_toast",
        title = "Balada 3D Marcada [B]",
        subtitle = target.name .. " • Toca automático aqui!",
        accent = target.accent,
    })
end

local function toggle_portable_speaker_here()
    local _ped, has_pos, px, py, pz, interior_id = get_player_ped_coords()
    if not has_pos then
        return
    end
    if portable_emitter ~= nil then
        portable_emitter = nil
        emit_cmd({
            action = "show_toast",
            title = "Caixinha 3D [C]",
            subtitle = "Caixinha de som portátil desligada",
            accent = "#a1a1aa",
        })
        return
    end

    local target_id = state.active_station
    local target_name = state.active_name or "ViceWaves"
    if grid_open then
        local vis = visible_stations()
        local sel = vis[selected_idx]
        if sel ~= nil then
            target_id = sel.id
            target_name = sel.name
        end
    end
    if target_id == nil and #state.stations > 0 then
        target_id = state.stations[1].id
        target_name = state.stations[1].name
    end
    if target_id == nil then
        return
    end

    portable_emitter = {
        x = px,
        y = py,
        z = pz,
        interior_id = interior_id,
        station_id = target_id,
        from_native_selector = false,
    }
    if state.active_station ~= target_id or state.paused then
        emit_cmd({ action = "select", station = target_id, toggle = false })
    end
    emit_cmd({
        action = "show_toast",
        title = "Caixinha 3D Ligada [C]",
        subtitle = target_name .. " • Som espacial 28m",
        accent = "#f4f4f5",
    })
end

local function hex32_to_handle(hex: string): string?
    if #hex ~= 32 then
        return nil
    end
    local chars: { string } = {}
    for i = 1, 31, 2 do
        local byte_val = tonumber(string.sub(hex, i, i + 1), 16)
        if byte_val == nil then
            return nil
        end
        table.insert(chars, string.char(byte_val))
    end
    local h = table.concat(chars)
    if vise.native.handle_valid(h) then
        return h
    end
    return nil
end

local function sync_native_wheel_track_labels()
    local raw_song = if mod_enabled and state.active_station ~= nil and state.track_title ~= ""
        then state.track_title
        else ""
    local raw_artist = if mod_enabled and state.active_station ~= nil and state.track_artist ~= ""
        then state.track_artist
        else ""

    -- Strip spam download website tags in Artist (e.g. `DANCEELEKTRO.NET`, `WWW.SOMESITE.COM`)
    if raw_artist ~= "" then
        local low_art = string.lower(raw_artist)
        if string.find(low_art, "www%.") ~= nil
            or string.find(low_art, "http") ~= nil
            or string.find(low_art, "%.com") ~= nil
            or string.find(low_art, "%.net") ~= nil
            or string.find(low_art, "%.org") ~= nil
            or string.find(low_art, "%.lt") ~= nil
            or string.find(low_art, "%.br") ~= nil
        then
            raw_artist = ""
        end
    end

    -- Extra safety dedup in Luau too (handles live hot-reload immediately!)
    if raw_song ~= "" and (raw_artist == "" or string.lower(raw_artist) == string.lower(raw_song)) then
        local l, r = string.match(raw_song, "^(.-)%s%-%s(.+)$")
        if l ~= nil and r ~= nil and #l > 0 and #r > 0 then
            raw_artist = l
            raw_song = r
        end
    end
    if raw_song ~= "" and (raw_artist == "" or string.lower(raw_artist) == string.lower(raw_song)) then
        raw_artist = state.active_name or ""
    end

    local song_txt = string.upper(raw_song)
    local artist_txt = string.upper(raw_artist)

    if song_txt == last_native_song_label and artist_txt == last_native_artist_label then
        return
    end
    last_native_song_label = song_txt
    last_native_artist_label = artist_txt

    local g: any = (vise :: any).gameui
    local has_tk = type(g) == "table" and type(g.text_key) == "function"
    local has_rel = type(g) == "table" and type(g.text_key_release) == "function"

    if has_rel then
        if active_song_key_hash ~= 0 then
            pcall(g.text_key_release, active_song_key_hash)
        end
        if active_artist_key_hash ~= 0 then
            pcall(g.text_key_release, active_artist_key_hash)
        end
    end
    active_song_key_hash = 0
    active_artist_key_hash = 0

    if has_tk and song_txt ~= "" then
        local ok_s, h_s = pcall(g.text_key, song_txt)
        if ok_s and type(h_s) == "number" and h_s ~= 0 then
            active_song_key_hash = h_s
        end
    end
    if has_tk and artist_txt ~= "" then
        local ok_a, h_a = pcall(g.text_key, artist_txt)
        if ok_a and type(h_a) == "number" and h_a ~= 0 then
            active_artist_key_hash = h_a
        end
    end

    if not logged_text_key_once and active_song_key_hash ~= 0 then
        logged_text_key_once = true
        vise.log(string.format(
            "ViceWaves roda: text_key dinamico ativo (song=0x%08X artist=0x%08X)",
            active_song_key_hash,
            active_artist_key_hash
        ))
    end

    emit_cmd({
        action = "set_wheel_meta",
        song_hash = active_song_key_hash,
        artist_hash = active_artist_key_hash,
    })
end

local function set_frontend_radio_mute(mute: boolean)
    if mute ~= frontend_radio_disabled then
        frontend_radio_disabled = mute
        pcall(vise.native.call, "AUDIO::SET_AUDIO_FLAG", "i32,b->", FRONTEND_RADIO_DISABLED_FLAG, mute)
    end
    if state.connected and last_sent_mute_stock ~= mute then
        last_sent_mute_stock = mute
        vise.log(string.format(
            "ViceWaves mute_stock=%s (in_vehicle=%s station=%s paused=%s %s)",
            tostring(mute),
            tostring(in_vehicle),
            tostring(state.active_station),
            tostring(state.paused),
            mute_dbg
        ))
        emit_cmd({ action = "set_wheel_meta", mute_stock = mute })
    end
end

local function set_world_emitter_mute(mute: boolean)
    if state.connected and last_sent_mute_world ~= mute then
        last_sent_mute_world = mute
        vise.log(string.format("ViceWaves mute_world_emitters=%s", tostring(mute)))
        emit_cmd({ action = "set_wheel_meta", mute_world_emitters = mute })
    end
end

-- Desligar: a roda volta 100% ao original (nomes e capas das radios do jogo). As vagas sao so
-- nome + capa por cima da radio original, entao tirar e recolocar e seguro na mesma partida.
local function teardown_native_wheel()
    local g: any = (vise :: any).gameui
    for _, binding in pairs(wheel_by_slot) do
        if binding.stock_hash ~= 0 then
            pcall(vise.native.call, "VISE::_CLEAR_TEXT_LABEL", "u32->b", binding.stock_hash)
        end
        -- picture_bind(asset, nil) tira a nossa capa e a vaga volta a mostrar a capa original.
        -- A imagem continua carregada para religar na hora.
        if binding.stock_name ~= nil and type(g) == "table" and type(g.picture_bind) == "function" then
            local name = WHEEL_PICTURE_NAME_FIX[binding.stock_name] or binding.stock_name
            pcall(g.picture_bind, vise.mm3_64(name), nil)
        end
    end
end

-- Ligar: nomes e capas do mod voltam por cima das mesmas vagas, na hora.
local function restore_native_wheel_labels()
    local g: any = (vise :: any).gameui
    local hashes: { number } = {}
    for _, binding in pairs(wheel_by_slot) do
        if type(g) == "table" and (type(g.picture_rgba) == "function" or type(g.picture_load) == "function") then
            local pic_key = load_wheel_pic(g, binding.wheel_pos, station_index_zero_based(binding.station_id))
            if pic_key ~= nil then
                binding.pic_key = pic_key
                if binding.stock_name ~= nil and type(g.picture_bind) == "function" then
                    bind_wheel_picture(g, binding.stock_name, pic_key)
                end
            end
        end
        if binding.stock_hash ~= 0 then
            pcall(vise.native.call, "VISE::_SET_TEXT_LABEL", "u32,buf->b", binding.stock_hash, make_nul_buf(binding.station_name))
            table.insert(hashes, binding.stock_hash)
        end
    end
    if #hashes > 0 then
        emit_cmd({ action = "set_wheel_meta", hashes = hashes })
    elseif MAX_WHEEL_STATIONS > 0 then
        wheel_setup_done = false
        wheel_retry_timer = 0.1
    end
    vise.log(string.format("ViceWaves wheel: religado, %d vagas com nome e capa do mod de novo", #hashes))
end

local function set_mod_enabled(enabled: boolean, notify: boolean)
    vise.log("ViceWaves: mod " .. (if enabled then "LIGADO" else "DESLIGADO") .. " (" .. (if notify then "tecla" else "sistema") .. ")")
    mod_enabled = enabled
    vise.storage.set("mod_enabled", mod_enabled)
    last_sent_mod_enabled = mod_enabled
    emit_cmd({ action = "set_enabled", enabled = mod_enabled, notify = notify })

    if not mod_enabled then
        wheel_owned = false
        last_wheel_station = nil
        last_radio_veh = nil
        portable_emitter = nil
        active_club_station = nil
        pre_club_station = nil
        active_club_key = nil
        club_entry_fired = false
        queued_club_station = nil
        personal_headphones_owned = false
        f3_manual_owned = false
        pending_wheel_key = ""
        pending_wheel_timer = 0.0
        set_frontend_radio_mute(false)
        set_world_emitter_mute(false)
        release_entity_radios(true)
        if world_radio_owned then
            world_radio_owned = false
        end
        state.we_owned = false
        if car_radio_muted then
            local cur_v = VehicleHelpers.current_vehicle()
            if cur_v ~= nil then
                pcall(vise.native.call, "AUDIO::_SET_ENTITY_RADIO_VOLUME", "h,f32,b->b", cur_v, 1.0, true)
            end
            car_radio_muted = false
        end
        sync_native_wheel_track_labels()
        teardown_native_wheel()
    else
        restore_native_wheel_labels()
    end
end

local function update_loading_screen_state(dt: number): boolean
    local ok_l1, load_act = pcall(vise.native.call, "DLC::GET_IS_LOADING_SCREEN_ACTIVE", "->b")
    local ok_l2, init_load = pcall(vise.native.call, "DLC::GET_IS_INITIAL_LOADING_SCREEN_ACTIVE", "->b")
    local ok_sw, switching = pcall(vise.native.call, "STREAMING::IS_PLAYER_SWITCH_IN_PROGRESS", "->b")
    local ok_fo, faded_out = pcall(vise.native.call, "CAMERA::IS_SCREEN_FADED_OUT", "->b")
    local ok_fg, fading_out = pcall(vise.native.call, "CAMERA::IS_SCREEN_FADING_OUT", "->b")

    local raw_loading = (ok_l1 and load_act == true)
        or (ok_l2 and init_load == true)
        or (ok_sw and switching == true)
    local raw_faded = (ok_fo and faded_out == true)
        or (ok_fg and fading_out == true)

    if raw_loading then
        post_load_grace = math.max(post_load_grace, 1.0)
        loading_screen_active = true
    elseif raw_faded then
        post_load_grace = math.max(post_load_grace, 0.35)
        loading_screen_active = true
    else
        if post_load_grace > 0.0 then
            post_load_grace = math.max(0.0, post_load_grace - dt)
        end
        loading_screen_active = (post_load_grace > 0.0)
    end

    return loading_screen_active
end

local function poll_and_send_game_context(dt: number, ped: string?, veh: string?)
    if not state.connected or not mod_enabled or game_paused or loading_screen_active then
        return
    end
    context_poll_timer -= dt
    if context_poll_timer > 0.0 then
        return
    end
    context_poll_timer = 0.25

    local ok_h, h = pcall(vise.native.call, "CLOCK::GET_CLOCK_HOURS", "->i32")
    local hour = if ok_h and type(h) == "number" then h else -1

    local ok_r, r = pcall(vise.native.call, "MISC::GET_RAIN_LEVEL", "->f32")
    local rain = if ok_r and type(r) == "number" then r else 0.0

    local speed_kmh = 0.0
    local veh_model = ""
    local veh_id = 0
    local is_rare = false
    local airborne = false
    local stunt_jump = false
    local slow_mo = false
    if in_vehicle and veh ~= nil and vise.native.handle_valid(veh) then
        local ok_s, spd = pcall(vise.native.call, "ENTITY::GET_ENTITY_SPEED", "h->f32", veh)
        if ok_s and type(spd) == "number" and spd > 0.0 then
            speed_kmh = spd * 3.6
        end
        local ok_m, vm = pcall(vise.native.call, "ENTITY::GET_ENTITY_MODEL", "h->u64", veh)
        if ok_m and vm ~= nil then
            if type(vm) == "number" then
                veh_model = string.format("0x%016X", vm)
            else
                veh_model = tostring(vm)
            end
        end
        veh_id = entity_numeric_id(veh)
        local ok_cls, cls = pcall(vise.native.call, "VEHICLE::GET_VEHICLE_CLASS", "h->i32", veh)
        if ok_cls and type(cls) == "number" and (cls == 6 or cls == 7) then
            is_rare = true
        end
        if speed_kmh >= 175.0 and veh_model ~= "" then
            fast_model_cache[veh_model] = true
        end
        if veh_model ~= "" and fast_model_cache[veh_model] then
            is_rare = true
        end
        if speed_kmh >= 65.0 then
            local ok_w, on_wheels = pcall(vise.native.call, "VEHICLE::IS_VEHICLE_ON_ALL_WHEELS", "h->b", veh)
            if ok_w and on_wheels == false then
                airborne = true
            end
        end
        local ok_sj, sj = pcall(vise.native.call, "MISC::IS_STUNT_JUMP_IN_PROGRESS", "->b")
        if ok_sj and sj == true then
            stunt_jump = true
        end
        if not grid_open and not game_paused then
            local ok_ts, ts = pcall(vise.native.call, "MISC::_GET_SCRIPT_TIME_SCALE", "->f32")
            if ok_ts and type(ts) == "number" and ts > 0.05 and ts < 0.92 then
                slow_mo = true
            end
        end
    end
    current_veh_model = veh_model
    current_veh_id = veh_id
    current_veh_is_rare = is_rare

    local wanted = 0
    if ped ~= nil and vise.native.handle_valid(ped) then
        local ok_w, w = pcall(vise.native.call, "PLAYER::GET_PLAYER_WANTED_LEVEL", "h->i32", ped)
        if ok_w and type(w) == "number" and w > 0 then
            wanted = math.floor(w)
        end
    end

    local in_club = active_club_station ~= nil
    local speaker_active = (last_sent_acoustic_mode == 2)
    local headphones_active = (not in_vehicle and not in_club and last_sent_acoustic_mode == 0 and not car_only)
    local rain_b = if rain >= 0.22 then 1 else 0
    local spd_b = if speed_kmh >= 155.0
        then 3
        elseif speed_kmh >= 135.0 then 2
        elseif speed_kmh >= 30.0 then 1
        else 0
    local ctx_key = string.format(
        "%d|%d|%d|%d|%d|%d|%s|%d|%d|%d|%d|%d|%d|%d|%d",
        hour,
        rain_b,
        spd_b,
        wanted,
        if in_vehicle then 1 else 0,
        if in_club then 1 else 0,
        veh_model,
        veh_id,
        if is_rare then 1 else 0,
        if airborne then 1 else 0,
        if stunt_jump then 1 else 0,
        if slow_mo then 1 else 0,
        if speaker_active then 1 else 0,
        if headphones_active then 1 else 0,
        if dialogue_active then 1 else 0
    )
    if ctx_key ~= last_ctx_key then
        last_ctx_key = ctx_key
        emit_cmd({
            action = "set_context",
            hour = hour,
            rain = rain,
            speed_kmh = speed_kmh,
            wanted = wanted,
            in_vehicle = in_vehicle,
            in_club = in_club,
            vehicle_model = veh_model,
            vehicle_id = veh_id,
            vehicle_is_rare = is_rare,
            airborne = airborne,
            stunt_jump = stunt_jump,
            slow_mo = slow_mo,
            speaker_active = speaker_active,
            headphones_active = headphones_active,
            dialogue = dialogue_active,
        })
    end
end

-- ---------------------------------------------------------------------------
-- Radio dos carros vizinhos (NPCs): so o mais perto toca, baixinho e abafado, sempre
-- soando de FORA. Some em missao, dialogo, pausa, F3 aberto e com o mod desligado.
-- ---------------------------------------------------------------------------
local neighbor_stop_now, update_neighbor_radio
do -- bloco fechado: as variaveis daqui nao contam no limite de 200 do Luau
local NEIGHBOR_RANGE = 18.0
local NEIGHBOR_SCAN_SECS = 0.5
local NEIGHBOR_SWITCH_MARGIN = 3.0
local NEIGHBOR_SWITCH_GAP = 1.1
local neighbor_scan_timer = 0.0
local neighbor_veh: string? = nil
local neighbor_sent_key: string? = nil
local neighbor_send_timer = 0.0
local neighbor_wait = 0.0
local neighbor_failed = false

-- ~1 em cada 3 carros tem o radio ligado; a decisao fica fixa para o mesmo carro.
local function neighbor_radio_on(h: string): boolean
    local sum = 0
    for i = 1, #h do
        sum = (sum * 31 + string.byte(h, i)) % 1000003
    end
    return sum % 3 == 0
end

local function neighbor_key_of(h: string): string
    return (string.gsub(h, ".", function(c: string): string
        return string.format("%02x", string.byte(c))
    end))
end

function neighbor_stop_now()
    if neighbor_sent_key ~= nil then
        emit_cmd({ action = "neighbor_stop" })
        neighbor_sent_key = nil
    end
    neighbor_veh = nil
end

local function scan_neighbor_vehicle(ped: string, px: number, py: number, pz: number, own_veh: string?): string?
    local out = buffer.create(16)
    local ok_n = pcall(vise.native.call, "PED::GET_PED_NEARBY_PEDS", "h,buf,i32->i32", ped, out, -1)
    if not ok_n then
        neighbor_failed = true
        vise.log("ViceWaves: busca de carros vizinhos falhou; radio dos outros carros desligado")
        return nil
    end
    local arr = read_u64_addr(out, 0)
    if arr == 0 then
        return nil
    end
    local head = vise.memory.read(arr, 0x28)
    if head == nil then
        return nil
    end
    local count = math.min(buffer.readu32(head, 0x08), 32)
    if count <= 0 then
        return nil
    end
    local refs = vise.memory.read(arr + 0x28, count * 16)
    if refs == nil then
        return nil
    end
    local best: string? = nil
    local best_d = NEIGHBOR_RANGE
    local cur_d = math.huge
    local seen: { [string]: boolean } = {}
    for i = 0, count - 1 do
        local h = buffer.readstring(refs, i * 16, 16)
        if h ~= ped and vise.native.handle_valid(h) then
            local v = VehicleHelpers.current_vehicle(h)
            if v ~= nil and v ~= own_veh and v ~= last_radio_veh and not seen[v] then
                seen[v] = true
                if neighbor_radio_on(v) and VehicleHelpers.is_engine_running(v) then
                    local ok_c, x, y, z = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", v, true)
                    if ok_c and type(x) == "number" then
                        local dx, dy, dz = x - px, y - py, z - pz
                        local d = math.sqrt(dx * dx + dy * dy + dz * dz)
                        if v == neighbor_veh then
                            cur_d = d
                        end
                        if d < best_d then
                            best, best_d = v, d
                        end
                    end
                end
            end
        end
    end
    -- Sem pula-pula: so troca quando o outro carro ficar claramente mais perto.
    if neighbor_veh ~= nil and cur_d < NEIGHBOR_RANGE and best ~= neighbor_veh and best_d > cur_d - NEIGHBOR_SWITCH_MARGIN then
        return neighbor_veh
    end
    return best
end

function update_neighbor_radio(dt: number, ped: string?, has_pos: boolean, px: number, py: number, pz: number, own_veh: string?)
    local allowed = state.connected and mod_enabled and not neighbor_failed and has_pos and ped ~= nil
        and not game_paused and not grid_open and state.mission_active ~= true and not dialogue_active
    if not allowed then
        neighbor_stop_now()
        return
    end
    if neighbor_wait > 0 then
        neighbor_wait -= dt
    end
    neighbor_scan_timer -= dt
    if neighbor_scan_timer <= 0 then
        neighbor_scan_timer = NEIGHBOR_SCAN_SECS
        neighbor_veh = scan_neighbor_vehicle(ped :: string, px, py, pz, own_veh)
    end
    local nv = neighbor_veh
    if nv == nil or not vise.native.handle_valid(nv) then
        neighbor_stop_now()
        return
    end
    local ok_c, x, y, z = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", nv, true)
    if not ok_c or type(x) ~= "number" then
        neighbor_stop_now()
        return
    end
    local _d, g, p, m = compute_spatial_3d(x, y, z, px, py, pz, 1.5, NEIGHBOR_RANGE, 0.85, "neighbor", nv, dt)

    -- Quanto passa: a pe um fundo baixo; dentro do carro bem menos, como som vazando de
    -- outro carro pelo vidro; com a sua radio tocando, quase nada.
    local own_radio_on = state.playing and not state.paused and not state.auto_paused
    -- Com a sua radio tocando no carro, nao mistura outra musica por baixo.
    if own_veh ~= nil and own_radio_on then
        neighbor_stop_now()
        return
    end
    local n_open = state.veh_openness(nv)
    local level, floor
    if own_veh ~= nil then
        if own_radio_on then
            level, floor = 0.035, 0.86
        else
            level, floor = 0.08, 0.80
        end
    else
        level = 0.16 + n_open * 0.18
        floor = clamp(CAR_EXTERIOR_MUFFLE * (1.0 - n_open * 0.71), 0.18, CAR_EXTERIOR_MUFFLE)
    end
    local gain = g * level
    local muffle = clamp(floor + m * 0.35, floor, 0.93)

    local key = neighbor_key_of(nv)
    if key ~= neighbor_sent_key then
        if neighbor_sent_key ~= nil then
            -- troca suave: o carro antigo some antes do novo aparecer
            emit_cmd({ action = "neighbor_stop" })
            neighbor_sent_key = nil
            neighbor_wait = NEIGHBOR_SWITCH_GAP
            return
        end
        if neighbor_wait > 0 then
            return
        end
        emit_cmd({ action = "neighbor_spatial", gain = 0.0, pan = p * 0.8, muffle = muffle })
        emit_cmd({ action = "neighbor_play", key = key })
        neighbor_sent_key = key
        neighbor_send_timer = 0.0
    end
    neighbor_send_timer -= dt
    if neighbor_send_timer <= 0 then
        neighbor_send_timer = 0.1
        emit_cmd({ action = "neighbor_spatial", gain = gain, pan = p * 0.8, muffle = muffle })
    end
end
end

-- Clima Vivo de Leonida v2: 4 camadas fisicas acopladas (ceu duplo + oceano + vento + pocas)
-- com transicoes suaves normalizadas (smoothstep), evolucao vizinho-a-vizinho por horario,
-- deteccao de sono/Wasted e seletor F6 spam-proof com confirmacao em 1,4s.
Wx.PRESETS = {
    clear = { target = "extrasunny", a = "extrasunny", b = "extrasunny", blend = 0.0, beaufort = 1, wind = 2.0, puddle = 0.0, light = nil },
    sun_clouds = { target = "clouds", a = "extrasunny", b = "clouds", blend = 0.52, beaufort = 2, wind = 4.0, puddle = 0.0, light = nil },
    sunshower = { target = "clearing", a = "extrasunny", b = "rain", blend = 0.36, beaufort = 3, wind = 6.5, puddle = 0.32, light = nil },
    clouds_fog = { target = "foggy", a = "clouds", b = "foggy", blend = 0.58, beaufort = 1, wind = 2.5, puddle = 0.08, light = nil },
    overcast_drizzle = { target = "drizzle", a = "overcast", b = "drizzle", blend = 0.48, beaufort = 3, wind = 7.0, puddle = 0.38, light = nil },
    rain_wind = { target = "rain", a = "rain", b = "wind", blend = 0.35, beaufort = 5, wind = 12.0, puddle = 0.68, light = nil },
    storm = { target = "thunder", a = "rain", b = "thunder", blend = 0.58, beaufort = 8, wind = 18.0, puddle = 0.88, light = { 8, 22 } },
    hail_storm = { target = "hail", a = "thunder", b = "hail", blend = 0.45, beaufort = 9, wind = 22.0, puddle = 0.94, light = { 5, 14 } },
    hurricane = { target = "hurricane", a = "thunder", b = "hurricane", blend = 0.78, beaufort = 12, wind = 28.0, puddle = 1.0, light = { 3, 8 } },
}

Wx.NATIVE_TO_PRESET = {
    extrasunny = "clear",
    clear = "clear",
    sunny = "clear",
    clouds = "sun_clouds",
    foggy = "clouds_fog",
    smog = "clouds_fog",
    overcast = "overcast_drizzle",
    drizzle = "overcast_drizzle",
    rain = "rain_wind",
    thunder = "storm",
    hail = "hail_storm",
    hurricane = "hurricane",
}

Wx.PRESET_ORDER = {
    "auto",
    "clear",
    "sun_clouds",
    "sunshower",
    "clouds_fog",
    "overcast_drizzle",
    "rain_wind",
    "storm",
    "hail_storm",
    "hurricane",
}

Wx.HUD_META = {
    auto = { "CLIMA AUTO", 0.44, 0.86, 0.78 },
    clear = { "SOL", 0.94, 0.78, 0.36 },
    night = { "NOITE", 0.72, 0.80, 0.92 },
    sun_clouds = { "SOL E NUVENS", 0.92, 0.82, 0.48 },
    sunshower = { "CHUVA C/ SOL", 0.56, 0.82, 0.94 },
    clouds_fog = { "NEBLINA", 0.74, 0.80, 0.86 },
    overcast_drizzle = { "GAROA", 0.48, 0.78, 0.92 },
    rain_wind = { "CHUVA", 0.36, 0.72, 0.96 },
    storm = { "TEMPESTADE", 0.68, 0.62, 0.94 },
    hail_storm = { "TEMPORAL", 0.76, 0.68, 0.96 },
    hurricane = { "FURACAO", 0.92, 0.44, 0.50 },
    -- Compatibilidade com clima nativo quando o motor continuo esta inativo
    clouds = { "NUVENS", 0.78, 0.82, 0.88 },
    overcast = { "NUBLADO", 0.64, 0.70, 0.78 },
    foggy = { "NEBLINA", 0.74, 0.80, 0.86 },
    drizzle = { "GAROA", 0.48, 0.78, 0.92 },
    rain = { "CHUVA", 0.36, 0.72, 0.96 },
    thunder = { "TEMPESTADE", 0.68, 0.62, 0.94 },
}

function Wx.ensure_hashes()
    if Wx.HASH_TO_KIND ~= nil or type(vise.joaat) ~= "function" then
        return
    end
    Wx.HASH_TO_KIND = {
        [vise.joaat("extrasunny")] = "clear",
        [vise.joaat("clear")] = "clear",
        [vise.joaat("sunny")] = "clear",
        [vise.joaat("clouds")] = "clouds",
        [vise.joaat("clearing")] = "clouds",
        [vise.joaat("overcast")] = "overcast",
        [vise.joaat("foggy")] = "foggy",
        [vise.joaat("smog")] = "foggy",
        [vise.joaat("drizzle")] = "drizzle",
        [vise.joaat("rain")] = "rain",
        [vise.joaat("thunder")] = "thunder",
        [vise.joaat("hurricane")] = "hurricane",
    }
    Wx.HASH_TO_NATIVE = {
        [vise.joaat("extrasunny")] = "extrasunny",
        [vise.joaat("clear")] = "clear",
        [vise.joaat("sunny")] = "sunny",
        [vise.joaat("clouds")] = "clouds",
        [vise.joaat("clearing")] = "clouds",
        [vise.joaat("overcast")] = "overcast",
        [vise.joaat("foggy")] = "foggy",
        [vise.joaat("smog")] = "smog",
        [vise.joaat("drizzle")] = "drizzle",
        [vise.joaat("rain")] = "rain",
        [vise.joaat("thunder")] = "thunder",
        [vise.joaat("hurricane")] = "hurricane",
        [vise.joaat("hail")] = "hail",
        [vise.joaat("wind")] = "wind",
    }
end

function Wx.poll_hud(dt: number)
    -- Fade dinamico igual ao HUD do GTA VI: so aparece por alguns segundos e some sozinho!
    if not grid_open and not game_paused and (vise.input.just_pressed("Z") or vise.input.just_pressed("Down")) then
        Wx.hud_hold = math.max(Wx.hud_hold, 7.0)
    end
    Wx.hud_hold = math.max(0.0, Wx.hud_hold - dt)
    if Wx.hud_hold > 0.0 and Wx.hud_cam_ok and not dialogue_active and not game_paused and not loading_screen_active then
        Wx.hud_alpha = math.min(1.0, Wx.hud_alpha + dt * 4.0)
    else
        Wx.hud_alpha = math.max(0.0, Wx.hud_alpha - dt * 1.4)
    end

    Wx.hud_poll -= dt
    if Wx.hud_poll > 0.0 then
        return
    end
    Wx.hud_poll = 0.5

    Wx.ensure_hashes()

    local ok_h, h = pcall(vise.native.call, "CLOCK::GET_CLOCK_HOURS", "->i32")
    if ok_h and type(h) == "number" then
        Wx.hud_hour = h
    end
    local ok_m, m = pcall(vise.native.call, "CLOCK::GET_CLOCK_MINUTES", "->i32")
    if ok_m and type(m) == "number" then
        Wx.hud_min = m
    end
    local ok_gc, gc_on = pcall(vise.native.call, "CAMERA::IS_GAMEPLAY_CAM_RENDERING", "->b")
    Wx.hud_cam_ok = (not ok_gc) or (gc_on == true)

    -- Gatilhos contextuais para aparecer sozinho junto do HUD do jogo
    if in_vehicle and not Wx.hud_last_veh then
        Wx.hud_hold = math.max(Wx.hud_hold, 7.5)
    end
    Wx.hud_last_veh = in_vehicle

    local _, _, _, _, _, cur_i = get_player_ped_coords()
    if type(cur_i) == "number" then
        if Wx.hud_last_int > 0 and cur_i == 0 then
            Wx.hud_hold = math.max(Wx.hud_hold, 8.0)
        end
        Wx.hud_last_int = cur_i
    end

    if Wx.active then
        Wx.hud_kind = Wx.cur_preset
    else
        local ok_r, rain = pcall(vise.native.call, "MISC::GET_RAIN_LEVEL", "->f32")
        local r = if ok_r and type(rain) == "number" then rain else 0.0
        local ok_wh, wh = pcall(vise.native.call, "MISC::GET_PREV_WEATHER_TYPE_HASH_NAME", "->u32")
        local mapped = if ok_wh and type(wh) == "number" and Wx.HASH_TO_KIND ~= nil
            then Wx.HASH_TO_KIND[wh]
            else nil
        if mapped ~= nil then
            Wx.hud_kind = mapped
        elseif r >= 0.45 then
            Wx.hud_kind = "rain"
        elseif r >= 0.08 then
            Wx.hud_kind = "drizzle"
        else
            Wx.hud_kind = "clear"
        end
    end

    if Wx.hud_last_kind ~= "" and Wx.hud_kind ~= Wx.hud_last_kind then
        Wx.hud_hold = math.max(Wx.hud_hold, 10.0)
    end
    Wx.hud_last_kind = Wx.hud_kind
end

function Wx.draw_badge(vw: number, vh: number)
    local a = Wx.hud_alpha
    if a <= 0.01 or not Wx.hud_enabled or not mod_enabled or grid_open or game_paused or loading_screen_active or not Wx.hud_cam_ok or dialogue_active then
        return
    end
    local is_night = Wx.hud_hour >= 19 or Wx.hud_hour <= 5
    local choosing = Wx.pending_id ~= ""
    local raw_kind = if choosing then Wx.pending_id else Wx.hud_kind
    local vis_kind = if raw_kind == "clear" and is_night then "night" else raw_kind
    local meta = Wx.HUD_META[vis_kind] or Wx.HUD_META.clear
    local label, ar, ag, ab = meta[1], meta[2], meta[3], meta[4]

    local txt = if choosing then ("> " .. label) else label
    local sc = clamp(vh / 1080.0, 0.75, 2.2)
    local bx = math.floor(24 * sc)
    local bw = math.floor((30 + #txt * 7.4) * sc)
    local bh = math.floor(22 * sc)
    local by = math.floor(vh - 246 * sc)

    -- Vidro escuro sutil sem borda neon (bem discreto, estilo HUD Rockstar)
    vise.ui.draw_rect(bx, by, bw, bh, 0.03, 0.04, 0.06, 0.42 * a, 6 * sc)
    vise.ui.draw_rect_outline(bx, by, bw, bh, 1.0, 1.0, 1.0, (if choosing then 0.24 else 0.10) * a, 6 * sc, 1.0)

    -- Icone geometrico compacto centralizado verticalmente
    local ix = bx + math.floor(8 * sc)
    local iy = by + math.floor(6 * sc)
    if vis_kind == "auto" then
        vise.ui.draw_rect(ix + 1 * sc, iy + 0.5 * sc, 5.5 * sc, 5.5 * sc, 0.94, 0.80, 0.40, 0.88 * a, 3 * sc)
        vise.ui.draw_rect(ix + 4 * sc, iy + 4.5 * sc, 6.5 * sc, 3.5 * sc, ar, ag, ab, 0.88 * a, 2 * sc)
        vise.ui.draw_rect(ix, iy + 6.5 * sc, 10 * sc, 2.0 * sc, ar, ag, ab, 0.62 * a, 1 * sc)
    elseif vis_kind == "clear" then
        vise.ui.draw_rect(ix + 1 * sc, iy + 1 * sc, 8 * sc, 8 * sc, ar, ag, ab, 0.88 * a, 4 * sc)
    elseif vis_kind == "night" then
        vise.ui.draw_rect(ix + 1 * sc, iy + 1 * sc, 8 * sc, 8 * sc, ar, ag, ab, 0.86 * a, 4 * sc)
        vise.ui.draw_rect(ix + 4 * sc, iy, 6 * sc, 6 * sc, 0.03, 0.04, 0.06, 0.90 * a, 3 * sc)
    elseif vis_kind == "sun_clouds" then
        vise.ui.draw_rect(ix + 4.5 * sc, iy - 0.5 * sc, 6 * sc, 6 * sc, 0.96, 0.80, 0.32, 0.90 * a, 3 * sc)
        vise.ui.draw_rect(ix, iy + 4.5 * sc, 10 * sc, 4.5 * sc, 0.82, 0.86, 0.92, 0.90 * a, 2 * sc)
        vise.ui.draw_rect(ix + 2 * sc, iy + 2.5 * sc, 5.5 * sc, 3.5 * sc, 0.84, 0.88, 0.94, 0.92 * a, 2 * sc)
    elseif vis_kind == "sunshower" then
        vise.ui.draw_rect(ix + 4.5 * sc, iy - 0.5 * sc, 5.5 * sc, 5.5 * sc, 0.96, 0.80, 0.32, 0.90 * a, 3 * sc)
        vise.ui.draw_rect(ix, iy + 3.5 * sc, 10 * sc, 4 * sc, 0.78, 0.84, 0.92, 0.90 * a, 2 * sc)
        vise.ui.draw_rect(ix + 2 * sc, iy + 8.5 * sc, 1.5 * sc, 2.5 * sc, 0.40, 0.78, 0.98, 0.88 * a, 1 * sc)
        vise.ui.draw_rect(ix + 6 * sc, iy + 8.5 * sc, 1.5 * sc, 2.5 * sc, 0.40, 0.78, 0.98, 0.88 * a, 1 * sc)
    elseif vis_kind == "foggy" or vis_kind == "clouds_fog" then
        vise.ui.draw_rect(ix + 1 * sc, iy, 9 * sc, 3.5 * sc, ar, ag, ab, 0.82 * a, 2 * sc)
        vise.ui.draw_rect(ix, iy + 4.5 * sc, 10 * sc, 2 * sc, ar, ag, ab, 0.68 * a, 1 * sc)
        vise.ui.draw_rect(ix + 2 * sc, iy + 7.5 * sc, 8 * sc, 2 * sc, ar, ag, ab, 0.56 * a, 1 * sc)
    elseif vis_kind == "hurricane" then
        vise.ui.draw_rect(ix, iy + 1 * sc, 10 * sc, 2 * sc, ar, ag, ab, 0.88 * a, 1 * sc)
        vise.ui.draw_rect(ix + 2 * sc, iy + 4.5 * sc, 8 * sc, 2 * sc, 0.45, 0.80, 0.95, 0.84 * a, 1 * sc)
        vise.ui.draw_rect(ix + 4 * sc, iy + 8 * sc, 5 * sc, 2 * sc, ar, ag, ab, 0.72 * a, 1 * sc)
    else
        local cy = if vis_kind == "clouds" or vis_kind == "overcast" then iy + 2 * sc else iy
        vise.ui.draw_rect(ix, cy + 3 * sc, 11 * sc, 4.5 * sc, ar, ag, ab, 0.85 * a, 2 * sc)
        vise.ui.draw_rect(ix + 2.5 * sc, cy + 0.5 * sc, 6 * sc, 4.5 * sc, ar, ag, ab, 0.88 * a, 2 * sc)
        if vis_kind == "drizzle" or vis_kind == "overcast_drizzle" or vis_kind == "rain" or vis_kind == "rain_wind" then
            local dh = if vis_kind == "rain" or vis_kind == "rain_wind" then 3.5 * sc else 2.5 * sc
            vise.ui.draw_rect(ix + 2 * sc, iy + 8 * sc, 1.5 * sc, dh, 0.40, 0.78, 0.98, 0.88 * a, 1 * sc)
            vise.ui.draw_rect(ix + 6 * sc, iy + 8.5 * sc, 1.5 * sc, dh, 0.40, 0.78, 0.98, 0.88 * a, 1 * sc)
            vise.ui.draw_rect(ix + 9.5 * sc, iy + 8 * sc, 1.5 * sc, dh, 0.40, 0.78, 0.98, 0.88 * a, 1 * sc)
        elseif vis_kind == "thunder" or vis_kind == "storm" or vis_kind == "hail_storm" then
            vise.ui.draw_rect(ix + 4.5 * sc, iy + 6.5 * sc, 3 * sc, 2.5 * sc, 0.96, 0.86, 0.32, 0.92 * a, 1 * sc)
            vise.ui.draw_rect(ix + 3.5 * sc, iy + 8 * sc, 2.5 * sc, 3 * sc, 0.96, 0.82, 0.24, 0.92 * a, 1 * sc)
        end
    end

    vise.ui.draw_text(bx + math.floor(25 * sc), by + math.floor(4.5 * sc), txt, 0.92, 0.94, 0.96, 0.88 * a)

    -- Barra discreta de confirmacao (1,4s) enquanto o usuario clica F6 varias vezes
    if choosing then
        local frac = 1.0 - clamp(Wx.pending_timer / math.max(0.1, Wx.SELECT_COMMIT_SECS), 0.0, 1.0)
        local pw = math.max(2 * sc, (bw - 8 * sc) * frac)
        vise.ui.draw_rect(bx + 4 * sc, by + bh - 2.5 * sc, pw, 2 * sc, ar, ag, ab, 0.92 * a, 1 * sc)
    end
end

function Wx.rnd(lo: number, hi: number): number
    return lo + math.random() * (hi - lo)
end

function Wx.smoothstep(t: number): number
    local x = clamp(t, 0.0, 1.0)
    return x * x * (3.0 - 2.0 * x)
end

function Wx.set_ocean(scale: number?)
    local ok = if scale == nil
        then pcall(vise.native.call, "WATER::_OVERRIDE_OCEAN_BEAUFORT_SCALE", "i32,b->", -1, false)
        else pcall(vise.native.call, "WATER::_OVERRIDE_OCEAN_BEAUFORT_SCALE", "i32,b->", scale, true)
    if not ok then
        vise.log("ViceWaves clima: _OVERRIDE_OCEAN_BEAUFORT_SCALE falhou (mar segue no automatico)")
    end
end

-- Usa a interpolacao nativa em C++ do proprio GTA VI (`0x03E920D0` -> `0x02370EB0`):
-- 1 unica chamada por mudanca de clima, sem spam de `SET_CURR_WEATHER_STATE(..., true)`
-- que causava piscadas no ceu e nas nuvens volumetricas.
function Wx.apply_native_transition(weather_name: string, duration: number): boolean
    return pcall(
        vise.native.call,
        "MISC::SET_WEATHER_TYPE",
        "u32,b,b,b,f32,b,b->",
        vise.joaat(weather_name),
        false,
        false,
        true,
        math.max(1.0, duration),
        false,
        false
    )
end

function Wx.release_native()
    pcall(vise.native.call, "MISC::CLEAR_OVERRIDE_WEATHER", "->")
    pcall(vise.native.call, "MISC::CLEAR_WEATHER_TYPE_PERSIST", "->")
    pcall(vise.native.call, "MISC::_SET_WEATHER_TYPE_FROZEN", "b->", false)
    Wx.set_ocean(nil)
    pcall(vise.native.call, "MISC::_CLEAR_PUDDLE_LEVEL_OVERRIDE", "->")
    pcall(vise.native.call, "MISC::SET_WIND_SPEED", "f32->", -1.0)
    Wx.last_beaufort_i = -1
end

function Wx.read_live_weather_name(): string
    Wx.ensure_hashes()
    local ok_wh, wh = pcall(vise.native.call, "MISC::GET_PREV_WEATHER_TYPE_HASH_NAME", "->u32")
    if ok_wh and type(wh) == "number" and Wx.HASH_TO_NATIVE ~= nil then
        local name = Wx.HASH_TO_NATIVE[wh]
        if type(name) == "string" and name ~= "" then
            return name
        end
    end
    return "extrasunny"
end

-- O clima que esta no ceu agora, traduzido para os nossos (nil = desconhecido).
function Wx.live_preset(): string?
    return Wx.NATIVE_TO_PRESET[Wx.read_live_weather_name()]
end

-- true = o ceu ja esta parado neste clima: pedir de novo so faria as nuvens recomecarem.
function Wx.sky_is(weather_name: string): boolean
    if Wx.sky_left > 0.0 then
        return false
    end
    local ok_wh, wh = pcall(vise.native.call, "MISC::GET_PREV_WEATHER_TYPE_HASH_NAME", "->u32")
    return ok_wh and wh == vise.joaat(weather_name)
end

function Wx.lightning_gap(preset_id: string): number?
    local preset = Wx.PRESETS[preset_id]
    if preset == nil or preset.light == nil then
        return nil
    end
    return Wx.rnd(preset.light[1], preset.light[2])
end

-- Transicao nativa unica em C++ do GTA VI (`MISC::SET_WEATHER_TYPE`),
-- acoplando oceano (1 grau por vez), vento e pocas sem re-chamar o clima e sem piscadas no ceu.
function Wx.morph_to(preset_id: string, duration: number, release_on_done: boolean)
    local dst = Wx.PRESETS[preset_id]
    if dst == nil then
        return
    end
    Wx.queued = nil
    -- Trocar de clima no meio de outra transicao pode dar um salto no ceu: espera a atual acabar.
    -- (So quando falta pouco; numa transicao longa do ciclo automatico o F6 continua valendo na hora.)
    if Wx.active and Wx.sky_left > 0.0 and Wx.sky_left <= Wx.MANUAL_MORPH_SECS and Wx.cur_preset ~= preset_id then
        Wx.queued = { preset_id, duration, release_on_done }
        return
    end
    if not Wx.active then
        local ok_r, r = pcall(vise.native.call, "MISC::GET_RAIN_LEVEL", "->f32")
        Wx.cur_puddle = if ok_r and type(r) == "number" then clamp(r, 0.0, 1.0) else 0.0
        -- Mar e vento partem do clima que ja esta no ceu, nao de um mar calmo inventado.
        local live = Wx.PRESETS[Wx.live_preset() or "clear"]
        Wx.cur_beaufort = live.beaufort
        Wx.cur_wind = live.wind
        Wx.last_beaufort_i = -1
        Wx.active = true
    end

    local dur = math.max(1.0, duration)
    Wx.morph_queue = {}
    Wx.cur_preset = preset_id
    Wx.cur_a = dst.target
    Wx.cur_b = dst.target
    Wx.cur_blend = 0.0
    Wx.release_after_morph = release_on_done
    Wx.from_beaufort = Wx.cur_beaufort
    Wx.dst_beaufort = dst.beaufort
    Wx.from_wind = Wx.cur_wind
    Wx.dst_wind = dst.wind
    Wx.dst_puddle = dst.puddle
    Wx.morph_total_dur = dur
    Wx.morph_total_elapsed = 0.0
    Wx.apply_cd = 0.0

    if not Wx.sky_is(dst.target) then
        Wx.sky_left = dur
        Wx.apply_native_transition(dst.target, dur)
    end

    local first = Wx.lightning_gap(preset_id)
    Wx.lightning_timer = if first ~= nil then dur * 0.45 + first else 0.0
end

function Wx.step_morph(dt: number)
    Wx.sky_left = math.max(0.0, Wx.sky_left - dt)
    if Wx.queued ~= nil and Wx.sky_left <= 0.0 then
        local q = Wx.queued
        Wx.queued = nil
        Wx.morph_to(q[1], q[2], q[3])
    end
    local env_dirty = Wx.morph_total_elapsed < Wx.morph_total_dur

    -- Evolucao fisica continua de oceano, vento e pocas (as pocas secam 3x mais devagar!)
    if env_dirty then
        Wx.morph_total_elapsed = math.min(Wx.morph_total_dur, Wx.morph_total_elapsed + dt)
        local mu = Wx.smoothstep(Wx.morph_total_elapsed / math.max(0.1, Wx.morph_total_dur))
        Wx.cur_beaufort = Wx.from_beaufort + (Wx.dst_beaufort - Wx.from_beaufort) * mu
        Wx.cur_wind = Wx.from_wind + (Wx.dst_wind - Wx.from_wind) * mu
    else
        Wx.cur_beaufort = Wx.dst_beaufort
        Wx.cur_wind = Wx.dst_wind
    end

    local pud_dirty = false
    if Wx.dst_puddle > Wx.cur_puddle + 0.002 then
        Wx.cur_puddle = math.min(Wx.dst_puddle, Wx.cur_puddle + dt / 40.0)
        pud_dirty = true
    elseif Wx.dst_puddle < Wx.cur_puddle - 0.002 then
        Wx.cur_puddle = math.max(Wx.dst_puddle, Wx.cur_puddle - dt / 120.0)
        pud_dirty = true
    end

    local bi = math.floor(clamp(Wx.cur_beaufort + 0.5, 0.0, 12.0))
    if bi ~= Wx.last_beaufort_i then
        Wx.last_beaufort_i = bi
        Wx.set_ocean(bi)
    end

    if Wx.release_after_morph and not env_dirty then
        Wx.release_native()
        Wx.active = false
        Wx.release_after_morph = false
        Wx.cur_preset = "clear"
        return
    end

    if not env_dirty and not pud_dirty then
        return
    end

    Wx.apply_cd -= dt
    if Wx.apply_cd <= 0.0 then
        if env_dirty then
            pcall(vise.native.call, "MISC::SET_WIND_SPEED", "f32->", Wx.cur_wind)
        end
        if pud_dirty then
            pcall(vise.native.call, "MISC::_SET_PUDDLE_LEVEL_OVERRIDE", "f32->", Wx.cur_puddle)
        end
        Wx.apply_cd = if env_dirty then 0.25 else 0.5
    end
end

function Wx.find_order_idx(id: string): number
    for i, name in ipairs(Wx.PRESET_ORDER) do
        if name == id then
            return i
        end
    end
    return 1
end

-- Seletor F6 100% spam-proof: clicar varias vezes so escolhe o alvo no badge.
-- ZERO chamadas nativas de clima/oceano ate parar de clicar por 1,4s!
function Wx.cycle_manual()
    if not vise.native.available() or not mod_enabled or game_paused or loading_screen_active or state.mission_active == true then
        return
    end
    if Wx.pending_id == "" then
        local cur = if Wx.manual_preset ~= ""
            then Wx.manual_preset
            elseif Wx.active then Wx.cur_preset
            else "auto"
        Wx.manual_idx = Wx.find_order_idx(cur)
    end
    Wx.manual_idx = (Wx.manual_idx % #Wx.PRESET_ORDER) + 1
    Wx.pending_id = Wx.PRESET_ORDER[Wx.manual_idx]
    Wx.pending_timer = Wx.SELECT_COMMIT_SECS
    Wx.hud_hold = math.max(Wx.hud_hold, 8.0)
end

function Wx.commit_manual()
    local chosen = Wx.pending_id
    Wx.pending_id = ""
    Wx.pending_timer = 0.0
    if chosen == "" then
        return
    end
    if chosen == "auto" then
        Wx.manual_preset = ""
        Wx.queued = nil
        Wx.phase_left = Wx.rnd(240.0, 420.0)
        Wx.hud_hold = math.max(Wx.hud_hold, 8.0)
        vise.log("ViceWaves clima [F6]: AUTO (ciclo vivo)")
    else
        Wx.manual_preset = chosen
        Wx.morph_to(chosen, Wx.MANUAL_MORPH_SECS, false)
        Wx.hud_kind = chosen
        Wx.hud_last_kind = chosen
        Wx.hud_hold = math.max(Wx.hud_hold, 10.0)
        vise.log("ViceWaves clima [F6]: " .. chosen)
    end
end

function Wx.pick_weighted(opts: { any }): string
    local total = 0.0
    for _, o in ipairs(opts) do
        total += o[2]
    end
    local r = math.random() * total
    local acc = 0.0
    for _, o in ipairs(opts) do
        acc += o[2]
        if r <= acc then
            return o[1]
        end
    end
    return opts[1][1]
end

function Wx.phase_duration(preset_id: string): number
    if preset_id == "clear" or preset_id == "sun_clouds" then
        return Wx.rnd(420, 780)
    elseif preset_id == "sunshower" then
        return Wx.rnd(240, 420)
    elseif preset_id == "storm" or preset_id == "hail_storm" then
        return Wx.rnd(300, 540)
    elseif preset_id == "hurricane" then
        return Wx.rnd(420, 660)
    end
    return Wx.rnd(360, 660)
end

-- Escolhe clima natural coerente para o horario (apos dormir/Wasted ou inicio do ciclo).
function Wx.pick_for_hour(hour: number): string
    if hour >= 4 and hour <= 8 then
        return Wx.pick_weighted({ { "clouds_fog", 35 }, { "sun_clouds", 35 }, { "clear", 30 } })
    elseif hour >= 9 and hour <= 13 then
        return Wx.pick_weighted({ { "clear", 55 }, { "sun_clouds", 45 } })
    elseif hour >= 14 and hour <= 18 then
        return Wx.pick_weighted({
            { "sun_clouds", 30 },
            { "clear", 25 },
            { "sunshower", 20 },
            { "overcast_drizzle", 15 },
            { "rain_wind", 10 },
        })
    end
    return Wx.pick_weighted({ { "clear", 50 }, { "sun_clouds", 30 }, { "overcast_drizzle", 20 } })
end

-- Evolucao organica vizinho-a-vizinho: nunca salta de sol para tempestade!
function Wx.next_organic(cur: string, hour: number): (string, number)
    local is_morning = hour >= 4 and hour <= 8
    local is_midday = hour >= 9 and hour <= 13
    local is_afternoon = hour >= 14 and hour <= 18
    local nxt = cur

    if cur == "clear" then
        if is_morning then
            nxt = Wx.pick_weighted({ { "clouds_fog", 35 }, { "sun_clouds", 45 }, { "clear", 20 } })
        elseif is_midday then
            nxt = Wx.pick_weighted({ { "clear", 45 }, { "sun_clouds", 55 } })
        elseif is_afternoon then
            nxt = Wx.pick_weighted({ { "sun_clouds", 65 }, { "sunshower", 20 }, { "clear", 15 } })
        else
            nxt = Wx.pick_weighted({ { "clear", 55 }, { "sun_clouds", 45 } })
        end
    elseif cur == "sun_clouds" then
        if is_morning then
            nxt = Wx.pick_weighted({ { "clear", 50 }, { "clouds_fog", 25 }, { "sun_clouds", 25 } })
        elseif is_midday then
            nxt = Wx.pick_weighted({ { "clear", 50 }, { "overcast_drizzle", 25 }, { "sun_clouds", 25 } })
        elseif is_afternoon then
            nxt = Wx.pick_weighted({ { "sunshower", 35 }, { "overcast_drizzle", 35 }, { "clear", 30 } })
        else
            nxt = Wx.pick_weighted({ { "clear", 55 }, { "overcast_drizzle", 30 }, { "clouds_fog", 15 } })
        end
    elseif cur == "clouds_fog" then
        nxt = if is_morning
            then Wx.pick_weighted({ { "sun_clouds", 65 }, { "clear", 20 }, { "overcast_drizzle", 15 } })
            else Wx.pick_weighted({ { "sun_clouds", 55 }, { "overcast_drizzle", 45 } })
    elseif cur == "sunshower" then
        nxt = Wx.pick_weighted({ { "sun_clouds", 50 }, { "overcast_drizzle", 30 }, { "rain_wind", 20 } })
    elseif cur == "overcast_drizzle" then
        if is_afternoon then
            nxt = Wx.pick_weighted({ { "rain_wind", 45 }, { "sun_clouds", 30 }, { "sunshower", 25 } })
        else
            nxt = Wx.pick_weighted({ { "sun_clouds", 50 }, { "rain_wind", 35 }, { "clouds_fog", 15 } })
        end
    elseif cur == "rain_wind" then
        if is_afternoon then
            nxt = Wx.pick_weighted({ { "storm", 40 }, { "overcast_drizzle", 40 }, { "sunshower", 20 } })
        else
            nxt = Wx.pick_weighted({ { "overcast_drizzle", 55 }, { "storm", 25 }, { "sun_clouds", 20 } })
        end
    elseif cur == "storm" then
        if math.random() < 0.02 then
            nxt = "hurricane"
        elseif is_afternoon and math.random() < 0.25 then
            nxt = "hail_storm"
        else
            nxt = "rain_wind"
        end
    elseif cur == "hail_storm" then
        nxt = "storm"
    elseif cur == "hurricane" then
        nxt = "storm"
    else
        nxt = Wx.pick_for_hour(hour)
    end

    return nxt, Wx.phase_duration(nxt)
end

-- Devolve clima, mar, vento e pocas ao ciclo do proprio jogo (limpo em missao/unload).
function Wx.finish(reason: string)
    if not Wx.active and Wx.manual_preset == "" and Wx.pending_id == "" then
        return
    end
    Wx.pending_id = ""
    Wx.pending_timer = 0.0
    Wx.manual_preset = ""
    Wx.morph_queue = {}
    Wx.release_after_morph = false
    Wx.queued = nil
    Wx.sky_left = 0.0
    Wx.release_native()
    Wx.active = false
    Wx.cur_preset = "clear"
    vise.log("ViceWaves clima: restaurado (" .. reason .. ")")
end

function Wx.tick(dt: number)
    if not vise.native.available() then
        return
    end
    Wx.poll_hud(dt)
    if not mod_enabled then
        -- Desligar o mod (Ctrl+F3 / L) devolve tambem o clima, o mar e o vento do jogo.
        Wx.finish("mod desligado")
        Wx.last_clock_mins = -1
        return
    end
    if state.mission_active == true then
        Wx.finish("missao")
        -- O relogio anda durante a missao: sem zerar, a volta parecia "o jogador dormiu" e o
        -- clima mudava em 8 s.
        Wx.last_clock_mins = -1
        return
    end
    if game_paused then
        return
    end

    -- Confirma selecao do F6 assim que o usuario parar de clicar por 1,4s
    if Wx.pending_id ~= "" then
        Wx.pending_timer -= dt
        if Wx.pending_timer <= 0.0 then
            Wx.commit_manual()
        end
    end

    -- Deteccao de sono / Wasted (salto >= 2h no relogio do jogo)
    local cur_mins = Wx.hud_hour * 60 + Wx.hud_min
    if Wx.last_clock_mins >= 0 then
        local jump = (cur_mins - Wx.last_clock_mins) % 1440
        if jump >= 120 and jump <= 1320 then
            Wx.pending_id = ""
            Wx.pending_timer = 0.0
            Wx.manual_preset = ""
            if Wx.boost then
                local next_p = Wx.pick_for_hour(Wx.hud_hour)
                -- Tela preta: troca ja, ninguem ve. Tela aberta: devagar, sem o ceu virar de repente.
                local ok_f, faded = pcall(vise.native.call, "CAMERA::IS_SCREEN_FADED_OUT", "->b")
                Wx.sky_left = 0.0
                Wx.morph_to(next_p, if ok_f and faded == true then 1.0 else Wx.JUMP_MORPH_SECS, false)
                Wx.phase_left = Wx.phase_duration(next_p)
                Wx.hud_hold = math.max(Wx.hud_hold, 9.0)
                vise.log(string.format("ViceWaves clima: salto no relogio (+%d min) -> %s (%02dh)", jump, next_p, Wx.hud_hour))
            elseif Wx.active then
                Wx.finish("salto_relogio")
            end
        end
    end
    Wx.last_clock_mins = cur_mins

    if Wx.active then
        Wx.step_morph(dt)
        if Wx.active and not Wx.release_after_morph and Wx.morph_total_elapsed >= Wx.morph_total_dur * 0.45 then
            local gap = Wx.lightning_gap(Wx.cur_preset)
            if gap ~= nil then
                Wx.lightning_timer -= dt
                if Wx.lightning_timer <= 0.0 then
                    Wx.lightning_timer = gap
                    pcall(vise.native.call, "MISC::FORCE_LIGHTNING_FLASH", "->")
                end
            end
        end
    end

    if Wx.manual_preset ~= "" or Wx.pending_id ~= "" then
        return
    end
    if not Wx.boost then
        Wx.finish("desligado")
        return
    end

    Wx.phase_left -= dt
    if Wx.phase_left > 0.0 then
        return
    end
    -- Ao comecar, continua do clima que esta no ceu (antes chutava pela hora e podia pular de chuva para sol).
    local base = if Wx.active then Wx.cur_preset else (Wx.live_preset() or Wx.pick_for_hour(Wx.hud_hour))
    local next_p, hold = Wx.next_organic(base, Wx.hud_hour)
    Wx.phase_left = hold
    Wx.morph_to(next_p, Wx.AUTO_MORPH_SECS, false)
    if state.connected then
        Wx.hud_hold = math.max(Wx.hud_hold, 9.0)
    end
    vise.log(string.format("ViceWaves clima: %s -> %s (%.0fs, %02dh)", base, next_p, hold, Wx.hud_hour))
end

-- Batida do carro: o som do mod NAO muda (sem chiado, engasgo ou comentario do DJ).
-- So anotamos a hora da pancada, porque nela o radio do proprio jogo pode desligar sozinho por um
-- tempo. O mod entendia "o jogador desligou o radio" e parava a musica; uma estacao escolhida no
-- F3 nem voltava depois.
function Guard.note_hit(veh: string)
    local ok_b, body = pcall(vise.native.call, "VEHICLE::GET_VEHICLE_BODY_HEALTH", "h->f32", veh)
    local ok_s, spd = pcall(vise.native.call, "ENTITY::GET_ENTITY_SPEED", "h->f32", veh)
    local b = if ok_b and type(body) == "number" then body else nil
    local s = if ok_s and type(spd) == "number" then spd * 3.6 else nil
    if Guard.hit_veh == veh then
        local dented = b ~= nil and Guard.hit_body ~= nil and Guard.hit_body - b >= 2.0
        local slammed = s ~= nil and Guard.hit_kmh ~= nil and Guard.hit_kmh - s >= 15.0
        if dented or slammed then
            Guard.hit_at = ui_pulse_time
        end
    end
    if Guard.hit_veh ~= veh or ui_pulse_time - Guard.hit_ref_at >= 0.25 then
        Guard.hit_veh = veh
        Guard.hit_ref_at = ui_pulse_time
        Guard.hit_body = b
        Guard.hit_kmh = s
    end
end

-- true = o radio do jogo caiu por causa de uma batida: a musica continua como estava.
-- Vale enquanto o motor funcionar (ou ate 10 s depois da pancada, se ele apagou). Termina quando o
-- radio do jogo volta ou o jogador sai do carro. Desligar pela roda sem bater segue parando na hora.
function Guard.hold_radio(veh: string, engine_on: boolean): boolean
    if Guard.radio_veh ~= veh then
        Guard.radio_hold = false
        Guard.radio_was_on = false
        return false
    end
    if not Guard.radio_hold and Guard.radio_was_on and ui_pulse_time - Guard.hit_at <= 3.0 then
        Guard.radio_hold = true
        if state.active_station ~= nil then
            vise.log("ViceWaves batida: o radio do jogo desligou sozinho; a musica do mod continua")
        end
    end
    Guard.radio_was_on = false
    return Guard.radio_hold == true and (engine_on or ui_pulse_time - Guard.hit_at <= 10.0)
end

local function poll_game_state(dt: number)
    if last_select_req_timer > 0 then
        last_select_req_timer = math.max(0.0, last_select_req_timer - dt)
    end
    if state.connected and last_sent_mod_enabled ~= mod_enabled then
        last_sent_mod_enabled = mod_enabled
        emit_cmd({ action = "set_enabled", enabled = mod_enabled, notify = false })
    end

    if not vise.native.available() then
        in_vehicle = false
        game_paused = false
        return
    end

    if not mod_enabled then
        if not wheel_setup_done then
            wheel_wait("ViceWaves desativado (aperte L no F3; ligue para as radios entrarem no carro)")
        end
        in_vehicle = VehicleHelpers.current_vehicle() ~= nil
        set_frontend_radio_mute(false)
        set_world_emitter_mute(false)
        sync_native_wheel_track_labels()
        neighbor_stop_now()
        return
    end

    try_setup_native_wheel(dt)
    tick_hidden_probe(dt)
    sync_native_wheel_track_labels()

    local veh = VehicleHelpers.current_vehicle()
    in_vehicle = veh ~= nil

    -- Capture ONLY genuine CObject world radio receivers (safehouse stereos / table boomboxes)
    -- observed by native_meta hook — NEVER ambient NPC traffic vehicles!
    if state.obs_seq > last_consumed_obs_seq and state.obs_hex ~= "" then
        last_consumed_obs_seq = state.obs_seq
        local obs_h = hex32_to_handle(state.obs_hex)
        if obs_h ~= nil and obs_h ~= veh and obs_h ~= last_radio_veh then
            local ok_ex, exists = pcall(vise.native.call, "ENTITY::DOES_ENTITY_EXIST", "h->b", obs_h)
            if ok_ex and exists == true then
                local ok_obj, is_obj = pcall(vise.native.call, "ENTITY::IS_ENTITY_AN_OBJECT", "h->b", obs_h)
                if ok_obj and is_obj == true then
                    world_radio_entity = obs_h
                end
            end
        end
    end

    local ok_pf, pause_flags = pcall(vise.native.call, "MISC::_GET_PAUSE_STATE_FLAGS", "->i32")
    local ok_cp, clock_paused = pcall(vise.native.call, "CLOCK::_IS_CLOCK_PAUSED", "->b")
    local ok_gt, game_timer = pcall(vise.native.call, "MISC::GET_GAME_TIMER", "->i32")
    local ok_ft, frame_time = pcall(vise.native.call, "MISC::GET_FRAME_TIME", "->f32")
    if ok_gt and type(game_timer) == "number" then
        if last_game_timer ~= nil and game_timer == last_game_timer then
            game_timer_frozen_secs += dt
        else
            game_timer_frozen_secs = 0.0
        end
        last_game_timer = game_timer
    else
        -- sem o cronometro nao da para provar que o jogo parou: o relogio sozinho nao pausa
        game_timer_frozen_secs = 0.0
    end
    local world_frozen = (not grid_open) and game_timer_frozen_secs >= 0.3
    local frame_frozen = (not grid_open) and ok_ft and type(frame_time) == "number" and frame_time <= 0.0001
    game_paused = (ok_pf and type(pause_flags) == "number" and pause_flags ~= 0)
        or (ok_cp and clock_paused == true and world_frozen)
        or frame_frozen

    local screen_blocked = update_loading_screen_state(dt)
    if screen_blocked and not grid_open then
        release_entity_radios(false)
        set_frontend_radio_mute(false)
        set_world_emitter_mute(false)
        if state.connected and (last_auto_pause ~= true or last_duck_factor ~= 0.0 or last_sent_game_paused ~= true) then
            last_duck_factor = 0.0
            last_auto_pause = true
            last_sent_game_paused = true
            last_sent_car_only = car_only
            emit_cmd({
                action = "set_duck",
                factor = 0.0,
                pan = 0.0,
                muffle = 0.0,
                acoustic_mode = 0,
                reverb = 0.0,
                auto_pause = true,
                game_paused = true,
                car_only = car_only,
            })
        end
        return
    end

    local ped, has_ped_pos, px, py, pz, cur_interior = get_player_ped_coords()

    local tuned_to_our_slot = false
    local veh_audio_active = false
    local want_frontend_mute = false
    local want_world_mute = false
    local spatial_active = false
    local spatial_gain = 1.0
    local spatial_pan = 0.0
    local spatial_muffle = 0.0
    local spatial_acoustic_mode = 0 -- 0=CarCabin, 1=ClubPA, 2=SmallSpeaker, 3=VenueAmbient, 4=OutdoorPA, 5=Headphones
    local spatial_reverb = 0.0
    local spatial_native_lpf = 0
    local spatial_native_hpf = 0
    local spatial_eq0_hz, spatial_eq0_db, spatial_eq0_q = 0, 0.0, 1.0
    local spatial_eq1_hz, spatial_eq1_db, spatial_eq1_q = 0, 0.0, 1.0
    local ok_vi, view_int_raw = pcall(vise.native.call, "INTERIOR::GET_INTERIOR_FROM_PRIMARY_VIEW", "->i32")
    local view_int = if ok_vi and type(view_int_raw) == "number" and view_int_raw > 0 then view_int_raw else 0

    if in_vehicle and veh ~= nil then
        local veh_eng_on = VehicleHelpers.is_engine_running(veh)
        local ok_ent, ent_on = pcall(vise.native.call, "AUDIO::_GET_ENTITY_RADIO_IS_ON", "h,b->b", veh, false)
        local veh_radio_powered = (ok_ent and ent_on == true) or (not ok_ent and veh_eng_on)
        local had_on_foot_owner = world_radio_owned or state.we_owned or personal_headphones_owned or (active_club_station ~= nil)

        -- Reset on-foot trackers while driving
        personal_headphones_owned = false
        world_radio_owned = false
        state.we_owned = false

        -- Leaving a club by vehicle restores normal station control
        if active_club_station ~= nil or active_club_key ~= nil then
            active_club_station = nil
            pre_club_station = nil
            active_club_key = nil
            club_entry_fired = false
            queued_club_station = nil
        end

        Guard.note_hit(veh)
        if wheel_setup_done then
            local ok_idx, cur_idx = pcall(vise.native.call, "AUDIO::GET_PLAYER_RADIO_STATION_INDEX", "->i32")
            local idx_num = if ok_idx and type(cur_idx) == "number" then cur_idx else 255
            local mapped: WheelSlotBinding? = nil
            local radio_on = false
            if veh_radio_powered then
                if idx_num >= 0 and idx_num < 255 then
                    radio_on = true
                    mapped = wheel_by_slot[idx_num]
                else
                    local ok_vh, veh_hash = pcall(vise.native.call, "AUDIO::_GET_ENTITY_RADIO_STATION", "h->u32", veh)
                    if ok_vh and type(veh_hash) == "number" and veh_hash ~= 0 then
                        mapped = wheel_by_hash[veh_hash]
                        if mapped ~= nil then
                            radio_on = true
                        end
                    end
                end
            end
            if radio_on then
                Guard.radio_veh = veh
                Guard.radio_idx = idx_num
                Guard.radio_hash = if mapped ~= nil then mapped.stock_hash else 0
                Guard.radio_was_on = true
                Guard.radio_hold = false
            elseif Guard.hold_radio(veh, veh_eng_on) then
                radio_on = true
                veh_radio_powered = true
                idx_num = Guard.radio_idx
                mapped = wheel_by_slot[idx_num]
                if mapped == nil and Guard.radio_hash ~= 0 then
                    mapped = wheel_by_hash[Guard.radio_hash]
                end
            end
            tuned_to_our_slot = mapped ~= nil
            mute_dbg = string.format("idx=%d powered=%s tuned=%s", idx_num, tostring(veh_radio_powered), tostring(tuned_to_our_slot))

            if had_on_foot_owner and mapped == nil and state.active_station ~= nil then
                emit_cmd({ action = "stop" })
                pending_wheel_key = ""
                pending_wheel_timer = 0.0
            end

            if tuned_to_our_slot and mapped ~= nil then
                want_frontend_mute = true
            end
            if car_radio_muted then
                pcall(vise.native.call, "AUDIO::_SET_ENTITY_RADIO_VOLUME", "h,f32,b->b", veh, 1.0, true)
                car_radio_muted = false
            end

            local key = if mapped ~= nil
                then ("VW:" .. mapped.station_id)
                elseif radio_on then ("STOCK:" .. tostring(idx_num))
                else "OFF"

            local apply_wheel_now = false
            if key ~= pending_wheel_key then
                local prev_key = pending_wheel_key
                pending_wheel_key = key
                -- If user was playing an F3-only station (e.g. Brasilidades FM) and actively turns
                -- the native L1/R1 car wheel to a stock station (The Wipe / World Wide FM), yield to it!
                if prev_key ~= "" and not wheel_owned and state.active_station ~= nil and mapped == nil then
                    wheel_owned = true
                    f3_manual_owned = false
                end
                if prev_key == "" or had_on_foot_owner then
                    pending_wheel_timer = 0.0
                    apply_wheel_now = true
                else
                    pending_wheel_timer = 0.045
                end
            elseif pending_wheel_timer > 0 then
                pending_wheel_timer -= dt
                if pending_wheel_timer <= 0 then
                    pending_wheel_timer = 0.0
                    apply_wheel_now = true
                end
            end

            if apply_wheel_now then
                if mapped ~= nil then
                    wheel_owned = true
                    f3_manual_owned = false
                    last_wheel_station = mapped.station_id
                    if state.active_station ~= mapped.station_id or state.paused then
                        request_select_station(mapped.station_id)
                    end
                elseif wheel_owned then
                    wheel_owned = false
                    last_wheel_station = nil
                    last_radio_veh = nil
                    if state.active_station ~= nil then
                        emit_cmd({ action = "stop" })
                    end
                end
            end
        end

        veh_audio_active = (tuned_to_our_slot and veh_radio_powered)
            or (f3_manual_owned and (veh_radio_powered or veh_eng_on) and state.active_station ~= nil and not state.paused)

        -- Track last vehicle playing ViceWaves so exiting keeps 3D exterior audio up to 26m!
        -- NOTE: Only hold `-100dB` stock mute when actually tuned to our wheel slot OR playing an
        -- explicit F3 station with the engine running (never in an unstarted car!).
        if veh_audio_active and state.active_station ~= nil and not state.paused then
            if tuned_to_our_slot or f3_manual_owned then
                want_frontend_mute = true
            end
            last_radio_veh = veh
        else
            last_radio_veh = nil
        end
    else
        -- ============================ ON FOOT ============================
        pending_wheel_key = ""
        pending_wheel_timer = 0.0
        car_radio_muted = false
        Guard.radio_hold = false
        Guard.radio_was_on = false

        local ok_hp, personal_on = pcall(vise.native.call, "AUDIO::_GET_LOCAL_PLAYER_RADIO_IS_ON", "->b")
        local headphones_native_on = ok_hp and personal_on == true
        local ok_idx, cur_idx = pcall(vise.native.call, "AUDIO::GET_PLAYER_RADIO_STATION_INDEX", "->i32")
        local idx_num = if ok_idx and type(cur_idx) == "number" then cur_idx else 255
        local mapped_foot = if idx_num >= 0 and idx_num < 255 then wheel_by_slot[idx_num] else nil

        -- 1. Check Nightclub / Bar 3D Zones (highest on-foot priority!)
        local matched_club: SavedClubZone? = nil
        local matched_live_int = 0
        local cur_room_key = if ped ~= nil then get_entity_room_key(ped) else 0
        if has_ped_pos and #saved_clubs > 0 then
            local best_d = 999999.0
            for _, c in ipairs(saved_clubs) do
                local dx, dy, dz = px - c.x, py - c.y, pz - c.z
                local d = math.sqrt(dx * dx + dy * dy + dz * dz)
                local c_range = c.range or CLUB_STAGE_RANGE
                local live_int = c.interior_id
                if d <= (c_range + 12.0) and (live_int == 0 or (cur_interior > 0 and live_int ~= cur_interior)) then
                    local ok_ci, ci = pcall(vise.native.call, "INTERIOR::GET_INTERIOR_AT_COORDS", "v3->i32", c.x, c.y, c.z)
                    if ok_ci and type(ci) == "number" and ci > 0 then
                        live_int = ci
                    end
                end
                local is_open_air = string.lower(c.entry_trigger or (if live_int > 0 then "interior" else "door")) == "door"
                -- Folga de 4 m para sair: parado bem na borda, a musica parava e recomecava sem parar.
                local reach = c_range + (if active_club_key == club_zone_key(c) then 4.0 else 0.0)
                local same_int = (live_int > 0 and cur_interior == live_int and d <= reach)
                local outdoor = (is_open_air and live_int == 0 and d <= reach)
                if (same_int or outdoor) and d < best_d then
                    best_d = d
                    matched_club = c
                    matched_live_int = live_int
                end
            end
        end

        -- Missao em andamento e opcao [M] ligada: a boate e da cena do jogo, nao nossa.
        local yield_club = matched_club ~= nil and mission_original_sound and state.mission_active == true
        if yield_club ~= club_yielded_to_mission then
            club_yielded_to_mission = yield_club
            vise.log(if yield_club
                then "ViceWaves boate em missao: som original do jogo mantido"
                else "ViceWaves boate: estacoes do mod de volta")
        end
        if yield_club then
            matched_club = nil
        end
        -- Delete dentro da balada: fica parado ate sair dela (antes religava no mesmo instante).
        if Guard.club_stopped_key ~= nil and not yield_club then
            if matched_club ~= nil and club_zone_key(matched_club) == Guard.club_stopped_key then
                matched_club = nil
            else
                Guard.club_stopped_key = nil
                Guard.club_stopped_station = nil
            end
        end

        if matched_club ~= nil and has_ped_pos then
            state.we_owned = false
            want_frontend_mute = true
            want_world_mute = true
            spatial_active = true
            spatial_acoustic_mode = 1 -- Nightclub PA DSP (sub-bass thump + hall acoustics)
            local ckey = club_zone_key(matched_club)
            local target_st = resolve_club_station_id(matched_club, ckey)
            if active_club_key ~= ckey then
                if active_club_key == nil then
                    pre_club_station = state.active_station
                end
                active_club_key = ckey
                club_entry_fired = false
                queued_club_station = nil
                active_club_station = nil
            end

            local trig = string.lower(
                matched_club.entry_trigger
                    or (if matched_live_int > 0 then "interior" else "door")
            )
            local inside_trigger = (trig == "door") or (matched_live_int == 0) or (cur_interior == matched_live_int)

            if not club_entry_fired then
                if inside_trigger then
                    club_entry_fired = true
                    active_club_station = target_st
                    queued_club_station = nil

                    local m_entry = matched_club.mission_entry_track or ""
                    local m_target = if type(matched_club.mission_script) == "string"
                        and matched_club.mission_script ~= ""
                        then matched_club.mission_script
                        else "any"
                    local n_entry = matched_club.entry_track or ""

                    if m_entry ~= "" and is_mission_script_active(m_target) then
                        emit_cmd({
                            action = "play_track",
                            station = target_st,
                            track_query = m_entry,
                            start_secs = matched_club.mission_entry_start_secs or 0.0,
                        })
                    elseif n_entry ~= "" and is_mission_script_active(matched_club.mission_script) then
                        emit_cmd({
                            action = "play_track",
                            station = target_st,
                            track_query = n_entry,
                            start_secs = matched_club.entry_start_secs or 0.0,
                        })
                    elseif state.active_station ~= target_st or state.paused then
                        emit_cmd({ action = "select", station = target_st, toggle = false })
                    end
                elseif active_club_station == nil then
                    active_club_station = target_st
                    if state.active_station ~= target_st or state.paused then
                        emit_cmd({ action = "select", station = target_st, toggle = false })
                    end
                end
            else
                if queued_club_station ~= nil and state.active_station == queued_club_station then
                    active_club_station = queued_club_station
                    queued_club_station = nil
                elseif target_st ~= active_club_station and queued_club_station ~= target_st then
                    queued_club_station = target_st
                    emit_cmd({
                        action = "select",
                        station = target_st,
                        toggle = false,
                        after_current = true,
                    })
                end
            end
            local c_range = matched_club.range or CLUB_STAGE_RANGE
            local base_rev = matched_club.reverb or 0.25
            local _d, g_val, p_val, m_val = compute_spatial_3d(
                matched_club.x,
                matched_club.y,
                matched_club.z,
                px,
                py,
                pz,
                22.0,
                c_range,
                0.80
            )
            local pan_scale = clamp((_d - 3.5) / 18.0, 0.14, 0.42)
            -- Minimum-level floor fades out over the last 20% of the range, so walking out of
            -- the zone is a smooth fade instead of a -7 dB step followed by a hard stop.
            local edge_fade = clamp((c_range - _d) / math.max(1.0, c_range * 0.20), 0.0, 1.0)
            local gain_floor = 0.52 * edge_fade
            spatial_gain = clamp(math.max(gain_floor, g_val) * 1.38, 0.0, 1.48)
            spatial_pan = p_val * pan_scale
            -- Same room: only air absorption + crowd (~6 kHz at the far end), not a wall (~1.8 kHz).
            spatial_muffle = m_val * 0.30
            local dist_t = clamp((_d - 6.0) / 24.0, 0.0, 1.0)
            spatial_reverb = clamp(base_rev * (0.72 + dist_t * 0.88), 0.16, 0.42)
            if (matched_club.room_key or 0) ~= 0 and cur_room_key ~= 0 and cur_room_key ~= matched_club.room_key then
                spatial_gain = clamp(math.max(0.46, g_val * 0.88), 0.44, 0.82)
                spatial_pan = p_val * 0.65
                spatial_muffle = clamp(m_val * 0.45 + 0.36, 0.36, 0.68)
                spatial_reverb = base_rev * 0.55
            end
        else
            -- Exited club zone -> stop club playback cleanly (or restore pre-club headphones)
            if active_club_station ~= nil or active_club_key ~= nil then
                active_club_station = nil
                active_club_key = nil
                club_entry_fired = false
                queued_club_station = nil
                if not car_only and pre_club_station ~= nil then
                    emit_cmd({ action = "select", station = pre_club_station, toggle = false })
                else
                    emit_cmd({ action = "stop" })
                end
                pre_club_station = nil
            end

            -- 2. Native On-Foot Headphones OR Native World Portable Speaker Selector
            if wheel_setup_done then
                if headphones_native_on then
                    if mapped_foot ~= nil then
                        want_frontend_mute = true
                        spatial_active = true
                        spatial_acoustic_mode = 5
                        spatial_gain = 1.0
                        spatial_pan = 0.0
                        spatial_muffle = 0.0
                        if state.active_station ~= mapped_foot.station_id or state.paused then
                            personal_headphones_owned = true
                            f3_manual_owned = false
                            request_select_station(mapped_foot.station_id)
                        end
                    elseif personal_headphones_owned then
                        personal_headphones_owned = false
                        emit_cmd({ action = "stop" })
                    end
                elseif personal_headphones_owned then
                    personal_headphones_owned = false
                    emit_cmd({ action = "stop" })
                end
            end

            -- 3. Evaluate Safehouse Stereo / World Radio CObject (30m, STRICTLY when radio is ON!),
            --    Portable Speaker [F10] (28m), or Parked Vehicle Exterior 3D (engine + radio ON!)
            if not spatial_active and has_ped_pos then
                if world_radio_entity ~= nil and vise.native.handle_valid(world_radio_entity) then
                    local ok_ex, ex = pcall(vise.native.call, "ENTITY::DOES_ENTITY_EXIST", "h->b", world_radio_entity)
                    local ok_obj, is_obj = false, false
                    if ok_ex and ex == true then
                        ok_obj, is_obj = pcall(vise.native.call, "ENTITY::IS_ENTITY_AN_OBJECT", "h->b", world_radio_entity)
                    end
                    if ok_ex and ex == true and ok_obj and is_obj == true then
                        local ok_on, obj_on = pcall(vise.native.call, "AUDIO::_GET_ENTITY_RADIO_IS_ON", "h,b->b", world_radio_entity, false)
                        local ok_st, obj_hash = pcall(vise.native.call, "AUDIO::_GET_ENTITY_RADIO_STATION", "h->u32", world_radio_entity)
                        local st_num = if ok_st and type(obj_hash) == "number" then obj_hash else 0
                        -- CRITICAL: require `ok_on and obj_on == true` so a DESLIGADO house stereo NEVER plays!
                        local mapped_obj = if (ok_on and obj_on == true) and st_num ~= 0 then wheel_by_hash[st_num] else nil
                        if mapped_obj ~= nil then
                            local ok_oc, ox, oy, oz = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", world_radio_entity, true)
                            if ok_oc and type(ox) == "number" then
                                -- Read GTA VI's native `[Triangulo] VOLUME (BAIXO / MEDIO / ALTO)` level live.
                                -- Stock radio audio for the speaker is muted at the `POSITIONED_RADIO`
                                -- category level in native_meta, leaving entity loudness untouched.
                                local ok_ld, raw_ld = pcall(
                                    vise.native.call,
                                    "AUDIO::_GET_ENTITY_RADIO_LOUDNESS",
                                    "h->f32",
                                    world_radio_entity
                                )
                                local ld = if ok_ld and type(raw_ld) == "number" and raw_ld > 0.01
                                    then clamp(raw_ld, 0.15, 1.0)
                                    else 0.65
                                local obj_full_r = 1.4 + ld * 1.8
                                local obj_max_r = 14.0 + ld * 22.0
                                local obj_level = 0.24 + 0.76 * ld

                                local d, g_val, p_val, m_val = compute_spatial_3d(
                                    ox,
                                    oy,
                                    oz,
                                    px,
                                    py,
                                    pz,
                                    obj_full_r,
                                    obj_max_r,
                                    0.80,
                                    "world_obj",
                                    nil,
                                    dt
                                )
                                local max_latch_d = if world_radio_owned then obj_max_r else math.min(16.0, obj_max_r)
                                if d < max_latch_d and g_val > 0.01 then
                                    spatial_active = true
                                    spatial_acoustic_mode = 2
                                    spatial_gain = g_val * obj_level
                                    spatial_pan = p_val
                                    spatial_muffle = m_val
                                    local obj_interior = get_entity_interior(world_radio_entity)
                                    local obj_room = get_entity_room_key(world_radio_entity)
                                    local ped_room = if ped ~= nil then get_entity_room_key(ped) else 0
                                    local obj_same_int = (obj_interior == cur_interior) or (obj_interior ~= 0 and obj_interior == view_int)
                                    if not obj_same_int then
                                        spatial_gain *= 0.48
                                        spatial_muffle = clamp(spatial_muffle + 0.34, 0.0, 0.94)
                                        spatial_reverb = if obj_interior ~= 0 then 0.03 else 0.0
                                    elseif obj_room ~= 0 and ped_room ~= 0 and obj_room ~= ped_room then
                                        spatial_gain *= 0.72
                                        spatial_muffle = clamp(spatial_muffle + 0.22, 0.0, 0.94)
                                        spatial_reverb = if obj_interior ~= 0 then 0.08 else 0.0
                                    else
                                        spatial_reverb = if obj_interior ~= 0 then 0.14 else 0.0
                                    end
                                    if state.we_vol > 0.002 and state.we_hash == st_num then
                                        local wdx, wdy, wdz = ox - state.we_x, oy - state.we_y, oz - state.we_z
                                        if (wdx * wdx + wdy * wdy + wdz * wdz) < 16.0 then
                                            spatial_native_lpf = state.we_lpf_hz
                                            spatial_native_hpf = state.we_hpf_hz
                                            spatial_eq0_hz = state.we_eq0_hz
                                            spatial_eq0_db = state.we_eq0_db
                                            spatial_eq0_q = state.we_eq0_q
                                            spatial_eq1_hz = state.we_eq1_hz
                                            spatial_eq1_db = state.we_eq1_db
                                            spatial_eq1_q = state.we_eq1_q
                                            if state.we_env > 0.02 and obj_same_int then
                                                spatial_reverb = clamp(math.max(spatial_reverb, 0.08 + state.we_env * 0.14), 0.0, 0.22)
                                            end
                                            local obj_occ_frac = clamp((state.we_occ_pct or 0) / 100.0, 0.0, 1.0)
                                            local obj_occ_scale = if state.we_lpf_hz >= 300 and state.we_lpf_hz < 16000 then 0.30 else 0.65
                                            spatial_muffle = clamp(math.max(spatial_muffle, obj_occ_frac * obj_occ_scale), 0.0, 0.94)
                                        end
                                    end
                                    if state.active_station ~= mapped_obj.station_id or state.paused then
                                        world_radio_owned = true
                                        f3_manual_owned = false
                                        request_select_station(mapped_obj.station_id)
                                    end
                                end
                            end
                        elseif world_radio_owned then
                            world_radio_owned = false
                            emit_cmd({ action = "stop" })
                        end
                    else
                        world_radio_entity = nil
                        if world_radio_owned then
                            world_radio_owned = false
                            emit_cmd({ action = "stop" })
                        end
                    end
                end
            end

            -- 3b. Static / World Venue & Outdoor Speaker (`audStaticRadioEmitter` / prop emitter observed by native_meta).
            -- Matches GTA VI's native environment class: VenueAmbient (3) for indoor bars/lounges/shops,
            -- OutdoorPA (4) for outdoor static speakers, SmallSpeaker (2) for dynamic prop boomboxes.
            -- Never repeats the station assigned to a nearby nightclub so outside and inside stay distinct.
            if not spatial_active and has_ped_pos and Guard.club_stopped_key == nil then
                if state.we_vol > 0.002 and state.we_hash ~= 0 then
                    local mapped_we = wheel_by_hash[state.we_hash]
                    if mapped_we ~= nil then
                        local target_we_id = mapped_we.station_id
                        -- Perto de uma boate a caixa de som tambem nao toca radio ao vivo (com a aba "Ao
                        -- Vivo" no Q, todas as vagas da roda sao ao vivo e a porta tocava uma delas).
                        local we_st = find_station_by_id(target_we_id)
                        local we_live = we_st ~= nil and we_st.is_live == true
                        for _, c in ipairs(saved_clubs) do
                            local cdx, cdy, cdz = state.we_x - c.x, state.we_y - c.y, state.we_z - c.z
                            if (cdx * cdx + cdy * cdy + cdz * cdz) < (65.0 * 65.0) and (we_live or target_we_id == c.station_id) then
                                local cands: { string } = {}
                                for _, st in ipairs(state.stations) do
                                    if st.mode == "radio" and not st.club and not st.is_live and st.track_count > 0 and st.id ~= c.station_id then
                                        table.insert(cands, st.id)
                                    end
                                end
                                if #cands > 0 then
                                    local seed = 0
                                    for i = 1, #state.we_id do
                                        seed = (seed * 31 + string.byte(state.we_id, i)) % 1000003
                                    end
                                    target_we_id = cands[(seed % #cands) + 1]
                                end
                                break
                            end
                        end

                        local d, g_val, p_val, m_val = compute_spatial_3d(
                            state.we_x,
                            state.we_y,
                            state.we_z,
                            px,
                            py,
                            pz,
                            1.8,
                            28.0,
                            0.78,
                            "static_spk",
                            nil,
                            dt
                        )
                        local ok_wi, we_int_raw = pcall(
                            vise.native.call,
                            "INTERIOR::GET_INTERIOR_AT_COORDS",
                            "v3->i32",
                            state.we_x,
                            state.we_y,
                            state.we_z
                        )
                        local we_int = if ok_wi and type(we_int_raw) == "number" then we_int_raw else 0
                        local we_same_int = (we_int == cur_interior) or (we_int ~= 0 and we_int == view_int)
                        local is_indoor_venue = (state.we_vt_kind == 1) and (state.we_indoor or we_int ~= 0)
                        local is_outdoor_pa = (state.we_vt_kind == 1 or state.we_vt_kind == 2) and not is_indoor_venue
                        local we_occ_frac = clamp((state.we_occ_pct or 0) / 100.0, 0.0, 1.0)
                        local has_rage_lpf = (state.we_lpf_hz >= 300 and state.we_lpf_hz < 16000)
                        local occ_muffle_scale = if has_rage_lpf then 0.35 else 0.78
                        if not we_same_int then
                            g_val *= 0.48
                        end
                        if d < 28.0 and g_val > 0.01 then
                            spatial_active = true
                            spatial_native_lpf = state.we_lpf_hz
                            spatial_native_hpf = state.we_hpf_hz
                            spatial_eq0_hz = state.we_eq0_hz
                            spatial_eq0_db = state.we_eq0_db
                            spatial_eq0_q = state.we_eq0_q
                            spatial_eq1_hz = state.we_eq1_hz
                            spatial_eq1_db = state.we_eq1_db
                            spatial_eq1_q = state.we_eq1_q
                            if is_indoor_venue then
                                spatial_acoustic_mode = 3
                                spatial_gain = clamp(g_val * clamp(0.32 + state.we_vol * 0.64, 0.14, 0.92), 0.0, 0.90)
                                spatial_pan = if we_same_int then p_val * 0.52 else p_val * 0.78
                                local base_m = if we_same_int then m_val * 0.38 else clamp(m_val * 0.55 + 0.36, 0.36, 0.92)
                                spatial_muffle = clamp(math.max(base_m, we_occ_frac * occ_muffle_scale), 0.0, 0.94)
                                spatial_reverb = clamp(if state.we_env > 0.02 then 0.16 + state.we_env * 0.18 else 0.24, 0.14, 0.34)
                                if not we_same_int then
                                    spatial_reverb *= 0.45
                                end
                            elseif is_outdoor_pa then
                                spatial_acoustic_mode = 4
                                spatial_gain = clamp(g_val * clamp(0.30 + state.we_vol * 0.64, 0.14, 0.88), 0.0, 0.86)
                                spatial_pan = p_val * 0.80
                                local base_m = if we_same_int then m_val * 0.68 else clamp(m_val + 0.34, 0.0, 0.94)
                                spatial_muffle = clamp(math.max(base_m, we_occ_frac * occ_muffle_scale), 0.0, 0.94)
                                spatial_reverb = clamp(state.we_env * 0.08, 0.0, 0.08)
                            else
                                spatial_acoustic_mode = 2
                                spatial_gain = clamp(g_val * clamp(0.28 + state.we_vol * 0.62, 0.12, 0.85), 0.0, 0.82)
                                spatial_pan = p_val
                                local base_m = if we_same_int then m_val else clamp(m_val + 0.34, 0.0, 0.94)
                                local prop_occ_scale = if has_rage_lpf then 0.30 else 0.82
                                spatial_muffle = clamp(math.max(base_m, we_occ_frac * prop_occ_scale), 0.0, 0.94)
                                spatial_reverb = if state.we_indoor or (we_int ~= 0 and we_same_int) then 0.13 else 0.0
                            end
                            state.we_owned = true
                            f3_manual_owned = false
                            if state.active_station ~= target_we_id or state.paused then
                                request_select_station(target_we_id)
                            end
                        elseif state.we_owned then
                            state.we_owned = false
                            emit_cmd({ action = "stop" })
                        end
                    elseif state.we_owned then
                        state.we_owned = false
                        emit_cmd({ action = "stop" })
                    end
                elseif state.we_owned then
                    state.we_owned = false
                    emit_cmd({ action = "stop" })
                end
            end

            if not spatial_active and has_ped_pos then
                if portable_emitter ~= nil and state.active_station ~= nil and not state.paused then
                    local d, g_val, p_val, m_val = compute_spatial_3d(
                        portable_emitter.x,
                        portable_emitter.y,
                        portable_emitter.z,
                        px,
                        py,
                        pz,
                        1.8,
                        PORTABLE_SPEAKER_RANGE,
                        0.72,
                        "speaker",
                        nil,
                        dt
                    )
                    if portable_emitter.from_native_selector and d < PORTABLE_SPEAKER_RANGE then
                        want_frontend_mute = true
                    end
                    if d < PORTABLE_SPEAKER_RANGE and g_val > 0.01 then
                        want_frontend_mute = true
                        spatial_active = true
                        spatial_acoustic_mode = 2
                        spatial_gain = g_val * 0.82
                        spatial_pan = p_val
                        spatial_muffle = m_val
                        local port_same_int = (portable_emitter.interior_id == cur_interior)
                            or (portable_emitter.interior_id ~= 0 and portable_emitter.interior_id == view_int)
                        if not port_same_int then
                            spatial_gain *= 0.52
                            spatial_muffle = clamp(spatial_muffle + 0.30, 0.0, 0.94)
                            spatial_reverb = if portable_emitter.interior_id ~= 0 then 0.03 else 0.0
                        else
                            spatial_reverb = if portable_emitter.interior_id ~= 0 then 0.14 else 0.0
                        end
                    end
                elseif last_radio_veh ~= nil then
                    if vise.native.handle_valid(last_radio_veh) then
                        local ok_ex, ex = pcall(vise.native.call, "ENTITY::DOES_ENTITY_EXIST", "h->b", last_radio_veh)
                        local ok_vr, veh_rad_on = false, false
                        local ok_vs, veh_st_hash = false, 0
                        if ok_ex and ex == true then
                            ok_vr, veh_rad_on = pcall(vise.native.call, "AUDIO::_GET_ENTITY_RADIO_IS_ON", "h,b->b", last_radio_veh, false)
                            ok_vs, veh_st_hash = pcall(vise.native.call, "AUDIO::_GET_ENTITY_RADIO_STATION", "h->u32", last_radio_veh)
                        end
                        local eng_on = ok_ex and ex == true and VehicleHelpers.is_engine_running(last_radio_veh)
                        local veh_still_playing = (ok_vr and veh_rad_on == true) or (not ok_vr and eng_on)
                        local mapped_veh = if ok_vs and type(veh_st_hash) == "number" and veh_st_hash ~= 0
                            then wheel_by_hash[veh_st_hash]
                            else nil
                        local veh_owns_vw = (mapped_veh ~= nil) or (f3_manual_owned and state.active_station ~= nil and not state.paused)
                        -- Keep 3D exterior audio whenever the car radio is left ON (engine running OR accessory/leave-on mode),
                        -- and stop immediately when the car radio turns OFF (e.g. normal exit / motorcycle dismount).
                        if veh_still_playing and veh_owns_vw then
                            local ok_vc, vx, vy, vz = pcall(
                                vise.native.call,
                                "ENTITY::GET_ENTITY_COORDS",
                                "h,b->v3",
                                last_radio_veh,
                                true
                            )
                            if ok_vc and type(vx) == "number" then
                                local d, g_val, p_val, m_val = compute_spatial_3d(
                                    vx,
                                    vy,
                                    vz,
                                    px,
                                    py,
                                    pz,
                                    1.5,
                                    CAR_EXTERIOR_RANGE,
                                    0.85,
                                    "own_car",
                                    last_radio_veh,
                                    dt
                                )
                                if d < CAR_EXTERIOR_RANGE and g_val > 0.01 then
                                    if mapped_veh == nil and f3_manual_owned then
                                        want_frontend_mute = true
                                        mute_entity_radio(last_radio_veh)
                                    end
                                    spatial_active = true
                                    -- Som do carro ouvido de fora: varia conforme portas, porta-malas,
                                    -- capota de conversivel e vidros quebrados.
                                    local veh_open = state.veh_openness(last_radio_veh)
                                    local eff_gain = CAR_EXTERIOR_GAIN + veh_open * 0.38
                                    local eff_muffle_floor = clamp(CAR_EXTERIOR_MUFFLE * (1.0 - veh_open * 0.78), 0.12, CAR_EXTERIOR_MUFFLE)
                                    spatial_gain = g_val * eff_gain
                                    spatial_pan = p_val * 0.8
                                    spatial_muffle = clamp(eff_muffle_floor + m_val * 0.35, eff_muffle_floor, 0.92)
                                    local veh_interior = get_entity_interior(last_radio_veh)
                                    if veh_interior ~= cur_interior then
                                        spatial_gain *= 0.50
                                        spatial_muffle = clamp(spatial_muffle + 0.28, 0.38, 0.94)
                                    end
                                    if mapped_veh ~= nil and (state.active_station ~= mapped_veh.station_id or state.paused) then
                                        request_select_station(mapped_veh.station_id)
                                    end
                                end
                            end
                        else
                            last_radio_veh = nil
                        end
                    else
                        last_radio_veh = nil
                    end
                end
            end

            -- Also mute stock radio while on foot in Headphones (Always) mode with an active station
            -- (boate cedida para a missao: a musica da cena toca sozinha, a nossa espera)
            if not car_only and not club_yielded_to_mission and state.active_station ~= nil and not state.paused then
                want_frontend_mute = true
            end
        end
    end

    -- No carro, com estacao nossa tocando pela roda ou pelo F3, a radio original nunca toca junto
    -- (nas vagas so renomeadas ela continua viva por baixo).
    if in_vehicle and state.active_station ~= nil and not state.paused and (wheel_owned or f3_manual_owned or tuned_to_our_slot) then
        want_frontend_mute = true
    end
    -- Rede de seguranca: a posicao da musica (E) vem da saida de audio real a cada 0,4 s.
    -- Calando o jogo e com a nossa parada por mais de 3 s, o som original volta.
    if (want_frontend_mute or want_world_mute) and not game_paused and not grid_open then
        local ours_on = state.connected and mod_enabled and state.active_station ~= nil
            and state.playing and not state.paused and not state.auto_paused
        -- durante a vinheta (locutor) a posicao da musica fica parada de proposito
        local moved = state.is_vinheta
            or math.abs(state.elapsed - Guard.last_elapsed) > 0.05
            or state.track_index ~= Guard.last_track
        if ours_on and moved then
            Guard.stalled_secs = 0.0
        else
            Guard.stalled_secs += dt
        end
    else
        Guard.stalled_secs = 0.0
    end
    Guard.last_elapsed = state.elapsed
    Guard.last_track = state.track_index
    local guard_now = Guard.stalled_secs >= Guard.SECS
    if guard_now ~= Guard.tripped then
        Guard.tripped = guard_now
        vise.log(if guard_now
            then string.format(
                "ViceWaves rede de seguranca: nossa musica parou (station=%s playing=%s paused=%s auto=%s) - som original do jogo devolvido",
                tostring(state.active_station), tostring(state.playing), tostring(state.paused), tostring(state.auto_paused))
            else "ViceWaves rede de seguranca: nossa musica voltou - jogo calado de novo")
    end
    if Guard.tripped then
        want_frontend_mute = false
        want_world_mute = false
    end

    release_entity_radios(false)
    set_frontend_radio_mute(want_frontend_mute or (wheel_rebuild_on_foot and mod_enabled and in_vehicle))
    set_world_emitter_mute(want_world_mute)

    -- Final output routing across all 5 environments:
    --   * Inside vehicle OR F3 open OR F12 Portable Headphones mode -> stereo 100%
    --   * Active 3D environment (Club 52m / Portable Speaker 28m / Car Exterior 32m / Native Headphones) -> 3D spatial gain + pan + muffle
    --   * Otherwise (car_only far away from car/speaker/club) -> auto-pause cleanly!
    local want_auto_pause = false
    local base_gain = 1.0
    local out_pan = 0.0
    local out_muffle = 0.0
    local out_acoustic_mode = 0
    local out_reverb = 0.0
    local out_native_lpf = 0
    local out_native_hpf = 0
    local out_fm_static = 0.0
    local out_eq0_hz, out_eq0_db, out_eq0_q = 0, 0.0, 1.0
    local out_eq1_hz, out_eq1_db, out_eq1_q = 0, 0.0, 1.0

    -- Cutscene / inicio de missao original: pausa suave para nao tocar musica do mod por cima da cena
    local ok_cs, cs_on = pcall(vise.native.call, "ANIMSCENE::_IS_CUTSCENE_PLAYING", "->b")
    local ok_gc, gc_on = pcall(vise.native.call, "CAMERA::IS_GAMEPLAY_CAM_RENDERING", "->b")
    local ok_fg, fg_on = pcall(vise.native.call, "AUDIO::_IS_FOREGROUND_MUSIC_EVENT_ACTIVE", "->b")
    local cam_not_gameplay = ok_gc and gc_on == false
    local car_stopped = (not in_vehicle) or (veh == nil)
    if in_vehicle and veh ~= nil then
        local ok_vs, vs = pcall(vise.native.call, "ENTITY::GET_ENTITY_SPEED", "h->f32", veh)
        car_stopped = not (ok_vs and type(vs) == "number" and vs >= 1.5)
    end
    local player_dead = false
    if ped ~= nil and vise.native.handle_valid(ped) then
        local ok_dd, dd = pcall(vise.native.call, "PED::IS_PED_DEAD_OR_DYING", "h,b->b", ped, true)
        player_dead = ok_dd and dd == true
    end
    local cutscene_pause = ((ok_cs and cs_on == true) and (cam_not_gameplay or (dialogue_active and car_stopped)))
        or ((ok_fg and fg_on == true) and (state.mission_active == true or cam_not_gameplay))

    if (game_paused or cutscene_pause or player_dead) and not grid_open then
        want_auto_pause = true
        base_gain = 0.0
    elseif grid_open then
        want_auto_pause = false
        base_gain = 1.0
        out_acoustic_mode = 5
    elseif in_vehicle then
        if veh_audio_active or (not car_only and f3_manual_owned) then
            want_auto_pause = false
            base_gain = 1.0
            out_acoustic_mode = 0
            local veh_open = if veh ~= nil then state.veh_openness(veh) else 0.0
            out_reverb = if veh_open < 0.35 then 0.045 * (1.0 - veh_open * 2.0) else 0.0
            -- Realistic FM signal in tunnels, underground garages, severe storms & dial retuning.
            -- Podcasts (Bluetooth/offline episodes) remain 100% immune.
            local target_fm = 0.0
            if state.active_mode ~= "podcast" and has_ped_pos then
                if cur_interior == 0 then
                    local ok_out, outside = pcall(vise.native.call, "INTERIOR::IS_COLLISION_MARKED_OUTSIDE", "v3->b", px, py, pz + 0.5)
                    if ok_out and outside == false then
                        state.tunnel_hold = (state.tunnel_hold or 0.0) + dt
                        if state.tunnel_hold >= 0.35 then
                            target_fm = 0.52
                            base_gain *= 0.88
                        end
                    else
                        state.tunnel_hold = 0.0
                    end
                else
                    state.tunnel_hold = 0.0
                end
                if target_fm < 0.16 then
                    local ok_rl, rl = pcall(vise.native.call, "MISC::GET_RAIN_LEVEL", "->f32")
                    if ok_rl and type(rl) == "number" and rl > 0.65 then
                        target_fm = math.max(target_fm, 0.16 * clamp((rl - 0.65) / 0.35, 0.0, 1.0))
                    end
                end
                local ok_rt, retuning = pcall(vise.native.call, "AUDIO::IS_RADIO_RETUNING", "->b")
                if ok_rt and retuning == true then
                    target_fm = math.max(target_fm, 0.38)
                end
            end
            state.fm_static_smooth = (state.fm_static_smooth or 0.0) + (target_fm - (state.fm_static_smooth or 0.0)) * clamp(dt * 2.2, 0.0, 1.0)
            out_fm_static = if state.fm_static_smooth > 0.008 then state.fm_static_smooth else 0.0
        else
            want_auto_pause = true
            base_gain = 0.0
        end
    elseif spatial_active then
        want_auto_pause = false
        base_gain = spatial_gain
        out_pan = spatial_pan
        out_muffle = spatial_muffle
        out_acoustic_mode = spatial_acoustic_mode
        out_reverb = spatial_reverb
        out_native_lpf = spatial_native_lpf
        out_native_hpf = spatial_native_hpf
        out_eq0_hz, out_eq0_db, out_eq0_q = spatial_eq0_hz, spatial_eq0_db, spatial_eq0_q
        out_eq1_hz, out_eq1_db, out_eq1_q = spatial_eq1_hz, spatial_eq1_db, spatial_eq1_q
        state.fm_static_smooth = 0.0
    elseif not car_only and not club_yielded_to_mission then
        want_auto_pause = false
        base_gain = 1.0
        out_acoustic_mode = 5
    else
        want_auto_pause = true
        base_gain = 0.0
    end

    if not grid_open and not in_vehicle and car_only and not spatial_active and f3_manual_owned then
        f3_manual_owned = false
    end

    local voice_duck = if not grid_open and not game_paused then compute_dialogue_duck(dt, ped, veh) else 1.0
    local want_duck = if want_auto_pause then 0.0 else clamp(base_gain * voice_duck, 0.0, 1.55)
    som_log_timer += dt
    if som_log_timer >= 10.0 then
        som_log_timer = 0.0
        vise.log(string.format("ViceWaves som: no_carro=%s volume=%d%% (base %d%% x fala %d%%) abafado=%d%% modo=%d pausa=%s",
            tostring(in_vehicle), math.floor(want_duck * 100 + 0.5), math.floor(base_gain * 100 + 0.5),
            math.floor(voice_duck * 100 + 0.5), math.floor(out_muffle * 100 + 0.5), out_acoustic_mode, tostring(want_auto_pause)))
    end

    -- So anota como "enviado" o que foi mesmo enviado: antes, o estado calculado enquanto o plugin
    -- ainda conectava ficava marcado como entregue e nunca chegava ate mudar de novo.
    if state.connected and (math.abs(want_duck - last_duck_factor) > 0.015
        or math.abs(out_pan - last_sent_pan) > 0.025
        or math.abs(out_muffle - last_sent_muffle) > 0.025
        or out_acoustic_mode ~= last_sent_acoustic_mode
        or math.abs(out_reverb - last_sent_reverb) > 0.02
        or math.abs(out_native_lpf - (state.last_sent_native_lpf or 0)) > 25
        or math.abs(out_native_hpf - (state.last_sent_native_hpf or 0)) > 20
        or math.abs(out_fm_static - (state.last_sent_fm_static or 0.0)) > 0.025
        or math.abs(out_eq0_hz - (state.last_sent_eq0_hz or 0)) > 30
        or math.abs(out_eq0_db - (state.last_sent_eq0_db or 0.0)) > 0.4
        or math.abs(out_eq1_hz - (state.last_sent_eq1_hz or 0)) > 30
        or math.abs(out_eq1_db - (state.last_sent_eq1_db or 0.0)) > 0.4
        or want_auto_pause ~= last_auto_pause
        or game_paused ~= last_sent_game_paused
        or car_only ~= last_sent_car_only
    )
    then
        last_duck_factor = want_duck
        last_sent_pan = out_pan
        last_sent_muffle = out_muffle
        last_sent_acoustic_mode = out_acoustic_mode
        last_sent_reverb = out_reverb
        state.last_sent_native_lpf = out_native_lpf
        state.last_sent_native_hpf = out_native_hpf
        state.last_sent_fm_static = out_fm_static
        state.last_sent_eq0_hz = out_eq0_hz
        state.last_sent_eq0_db = out_eq0_db
        state.last_sent_eq1_hz = out_eq1_hz
        state.last_sent_eq1_db = out_eq1_db
        last_auto_pause = want_auto_pause
        last_sent_game_paused = game_paused
        last_sent_car_only = car_only
        do
            emit_cmd({
                action = "set_duck",
                factor = want_duck,
                pan = out_pan,
                muffle = out_muffle,
                acoustic_mode = out_acoustic_mode,
                reverb = out_reverb,
                native_lpf = out_native_lpf,
                native_hpf = out_native_hpf,
                fm_static = out_fm_static,
                eq0_hz = out_eq0_hz,
                eq0_db = out_eq0_db,
                eq0_q = out_eq0_q,
                eq1_hz = out_eq1_hz,
                eq1_db = out_eq1_db,
                eq1_q = out_eq1_q,
                auto_pause = want_auto_pause,
                game_paused = game_paused,
                car_only = car_only,
            })
        end
    end

    if game_paused then
        neighbor_stop_now()
    else
        update_neighbor_radio(dt, ped, has_ped_pos, px, py, pz, if in_vehicle then veh else nil)
    end
    poll_and_send_game_context(dt, ped, veh)
end

-- ---------------------------------------------------------------------------
-- Input handling (tick thread ONLY)
-- ---------------------------------------------------------------------------

local function key_pressed(name: string): boolean
    return vise.input.just_pressed(name)
end

local function pad_pressed(btn: string): boolean
    return vise.input.pad_connected() and vise.input.pad_just_pressed(btn)
end

local function pad_down(btn: string): boolean
    return vise.input.pad_connected() and vise.input.pad_is_down(btn)
end

local function handle_input()
    -- Liga/desliga o ViceWaves sem abrir o F3: Ctrl + F3 (controle: segure LB + D-Pad Baixo).
    if not slot_modal_open
        and ((vise.input.is_down("CTRL") and key_pressed("F3")) or (pad_down("LB") and pad_pressed("DPAD_DOWN")))
    then
        set_mod_enabled(not mod_enabled, true)
        return
    end
    if key_pressed("F6") then
        Wx.cycle_manual()
        return
    end
    local toggle_hit = key_pressed("F3") or (pad_down("LB") and pad_pressed("DPAD_UP"))
    if toggle_hit then
        if ui_pulse_time - (Guard.f3_last_t or 0.0) < 0.25 then
            return
        end
        Guard.f3_last_t = ui_pulse_time
        grid_open = not grid_open
        if not grid_open then
            if slot_modal_open then
                slot_modal_open = false
                slot_modal_target = nil
                emit_ui_state()
            end
        else
            toast_timer = 0
            local vis = visible_stations()
            if state.active_station ~= nil then
                for i, st in ipairs(vis) do
                    if st.id == state.active_station then
                        selected_idx = i
                        break
                    end
                end
            end
            ensure_selection_bounds()
        end
        return
    end

    if not grid_open then
        if mod_enabled and state.active_station ~= nil then
            if key_pressed("F2") then
                emit_cmd({ action = "toggle_pause" })
            elseif key_pressed("PAGEUP") then
                emit_cmd({ action = "next" })
            elseif key_pressed("PAGEDOWN") then
                emit_cmd({ action = "prev" })
            elseif key_pressed("HOME") then
                emit_cmd({ action = "seek", delta = -15 })
            elseif key_pressed("END") then
                emit_cmd({ action = "seek", delta = 15 })
            end
        end
        return
    end

    -- Modal picker active: intercept all keys exclusively until closed or confirmed
    if slot_modal_open then
        if key_pressed("ESCAPE") or key_pressed("BACKSPACE") or key_pressed("F") or pad_pressed("B") then
            slot_modal_open = false
            slot_modal_target = nil
            emit_ui_state()
            return
        elseif key_pressed("UP") or pad_pressed("DPAD_UP") then
            slot_modal_idx = if slot_modal_idx > 1 then slot_modal_idx - 1 else MAX_WHEEL_STATIONS
            emit_ui_state()
            return
        elseif key_pressed("DOWN") or pad_pressed("DPAD_DOWN") then
            slot_modal_idx = if slot_modal_idx < MAX_WHEEL_STATIONS then slot_modal_idx + 1 else 1
            emit_ui_state()
            return
        elseif key_pressed("ENTER") or pad_pressed("A") then
            local tgt = slot_modal_target
            slot_modal_open = false
            slot_modal_target = nil
            if tgt ~= nil then
                assign_station_to_wheel_slot(slot_modal_idx, tgt)
            else
                emit_ui_state()
            end
            return
        end

        local modal_pick: number? = nil
        if key_pressed("1") or key_pressed("NUM1") or key_pressed("NUMPAD1") then
            modal_pick = 1
        elseif key_pressed("2") or key_pressed("NUM2") or key_pressed("NUMPAD2") then
            modal_pick = 2
        elseif key_pressed("3") or key_pressed("NUM3") or key_pressed("NUMPAD3") then
            modal_pick = 3
        elseif key_pressed("4") or key_pressed("NUM4") or key_pressed("NUMPAD4") then
            modal_pick = 4
        end
        if modal_pick ~= nil then
            local tgt = slot_modal_target
            slot_modal_open = false
            slot_modal_target = nil
            if tgt ~= nil then
                assign_station_to_wheel_slot(modal_pick, tgt)
            else
                emit_ui_state()
            end
        end
        return
    end

    -- Master Power Switch [L = Ligar] inside F3. Not F4: the VISE Menu opens on F4 too,
    -- so one press toggled ViceWaves AND opened the trainer menu on top of the grid.
    if key_pressed("L") then
        set_mod_enabled(not mod_enabled, true)
        return
    end

    -- 3D World Audio Placement (inside F3 with B / C so VODKA F9/F10 overlays never conflict!)
    if not in_vehicle then
        if key_pressed("B") then
            if not mod_enabled then
                set_mod_enabled(true, false)
            end
            toggle_club_zone_here()
            return
        elseif key_pressed("C") then
            if not mod_enabled then
                set_mod_enabled(true, false)
            end
            toggle_portable_speaker_here()
            return
        end
    end

    if key_pressed("BACKSPACE") or pad_pressed("B") then
        grid_open = false
        return
    end

    -- F3 B2 nao tem abas de categoria: LB / RB andam de 6 em 6 na fileira de radios.
    local page_step = 0
    if pad_pressed("LB") then
        page_step = -GRID_COLS
    elseif pad_pressed("RB") then
        page_step = GRID_COLS
    end

    local vis = visible_stations()
    local count = #vis
    if count > 0 then
        if key_pressed("LEFT") or pad_pressed("DPAD_LEFT") then
            selected_idx = if selected_idx > 1 then selected_idx - 1 else count
            ensure_selection_bounds()
        elseif key_pressed("RIGHT") or pad_pressed("DPAD_RIGHT") then
            selected_idx = if selected_idx < count then selected_idx + 1 else 1
            ensure_selection_bounds()
        elseif page_step ~= 0 then
            selected_idx = clamp(selected_idx + page_step, 1, count)
            ensure_selection_bounds()
        end

        if key_pressed("ENTER") or pad_pressed("A") then
            local st = vis[selected_idx]
            if st ~= nil and st.is_live and (active_club_key ~= nil or Guard.club_stopped_key ~= nil) then
                emit_cmd({
                    action = "show_toast",
                    title = "Radio ao vivo nao toca na balada",
                    subtitle = "Aperte Q e escolha uma radio do mod",
                    accent = "#f59e0b",
                })
                return
            end
            if st ~= nil then
                if not mod_enabled then
                    set_mod_enabled(true, false)
                end
                wheel_owned = false
                world_radio_owned = false
                state.we_owned = false
                f3_manual_owned = true
                portable_emitter = nil
                if Guard.club_stopped_key ~= nil then
                    -- escolheu uma estacao depois do Delete: a balada volta tocando a escolhida
                    active_club_key = Guard.club_stopped_key
                    active_club_station = Guard.club_stopped_station
                    club_entry_fired = true
                    Guard.club_stopped_key = nil
                    Guard.club_stopped_station = nil
                end
                last_select_req_station = nil
                last_select_req_timer = 0.0
                emit_cmd({ action = "select", station = st.id, toggle = true })
            end
        end

        if key_pressed("F") or pad_pressed("RS") or pad_pressed("VIEW") then
            local st = vis[selected_idx]
            if st ~= nil then
                if state.wheel_mode ~= "quatro" then
                    -- a janela das 4 vagas so vale na aba "4 radios"
                    emit_cmd({
                        action = "show_toast",
                        title = "Nesta aba nao ha 4 vagas",
                        subtitle = "Aperte Q ate 4 radios para escolher",
                        accent = "#f59e0b",
                    })
                elseif not wheel_setup_done then
                    emit_cmd({
                        action = "show_toast",
                        title = "Roda Nativa Indisponivel",
                        subtitle = "Entre no jogo primeiro para carregar os 4 slots",
                        accent = "#f59e0b",
                    })
                else
                    slot_modal_target = st
                    slot_modal_idx = get_wheel_slot_for_station(st.id) or MAX_WHEEL_STATIONS
                    slot_modal_open = true
                    emit_ui_state()
                end
            end
            return
        end

        local slot_pick: number? = nil
        if key_pressed("1") or key_pressed("NUM1") or key_pressed("NUMPAD1") then
            slot_pick = 1
        elseif key_pressed("2") or key_pressed("NUM2") or key_pressed("NUMPAD2") then
            slot_pick = 2
        elseif key_pressed("3") or key_pressed("NUM3") or key_pressed("NUMPAD3") then
            slot_pick = 3
        elseif key_pressed("4") or key_pressed("NUM4") or key_pressed("NUMPAD4") then
            slot_pick = 4
        end
        if slot_pick ~= nil then
            local st = vis[selected_idx]
            if st ~= nil then
                assign_station_to_wheel_slot(slot_pick, st)
            end
            return
        end
    end

    if key_pressed("F2") or pad_pressed("Y") then
        emit_cmd({ action = "toggle_pause" })
    elseif key_pressed("DELETE") or pad_pressed("X") then
        wheel_owned = false
        world_radio_owned = false
        state.we_owned = false
        f3_manual_owned = false
        last_radio_veh = nil
        portable_emitter = nil
        if active_club_key ~= nil then
            Guard.club_stopped_key = active_club_key
            Guard.club_stopped_station = active_club_station
        end
        active_club_station = nil
        active_club_key = nil
        club_entry_fired = false
        queued_club_station = nil
        emit_cmd({ action = "stop" })
    elseif key_pressed("PAGEDOWN") then
        emit_cmd({ action = "prev" })
    elseif key_pressed("PAGEUP") then
        emit_cmd({ action = "next" })
    elseif key_pressed("HOME") then
        emit_cmd({ action = "seek", delta = -15 })
    elseif key_pressed("END") then
        emit_cmd({ action = "seek", delta = 15 })
    elseif key_pressed("MINUS") or key_pressed("SUBTRACT") or pad_pressed("LT") then
        local v = clamp(state.volume - 0.05, 0.0, 1.0)
        state.volume = v
        emit_cmd({ action = "volume", value = v })
    elseif key_pressed("EQUALS") or key_pressed("ADD") or pad_pressed("RT") then
        local v = clamp(state.volume + 0.05, 0.0, 1.0)
        state.volume = v
        emit_cmd({ action = "volume", value = v })
    elseif key_pressed("F12") then
        car_only = not car_only
        vise.storage.set("car_only", car_only)
        last_auto_pause = nil
        last_sent_car_only = car_only
        emit_cmd({ action = "set_mode", car_only = car_only, notify = true })
    elseif key_pressed("M") then
        mission_original_sound = not mission_original_sound
        vise.storage.set("mission_original_sound", mission_original_sound)
        emit_ui_state()
        emit_cmd({
            action = "show_toast",
            title = "Boate em missao [M]",
            subtitle = if mission_original_sound
                then "Som original do jogo nas missoes (fora delas, toca o mod)"
                else "Mod toca na boate mesmo durante missao",
            accent = if mission_original_sound then "#22c55e" else "#f59e0b",
        })
    elseif key_pressed("K") then
        Wx.boost = not Wx.boost
        vise.storage.set("rain_boost", Wx.boost)
        if Wx.boost then
            Wx.phase_left = 5.0 -- ligou: ja sorteia logo
        end
        emit_cmd({
            action = "show_toast",
            title = "Clima Dinamico [K]",
            subtitle = if Wx.boost
                then "Ligado: chuva, temporal, neblina e furacao (fora de missao)"
                else "Desligado: clima normal do jogo",
            accent = if Wx.boost then "#38bdf8" else "#94a3b8",
        })
    elseif key_pressed("Q") then
        -- Roda do carro em ciclo (4 modos): 4 radios -> todas -> original -> mundo (Ao Vivo) -> 4 radios
        local prev_mode = state.wheel_mode
        local modo = if prev_mode == "quatro" then "todas"
            elseif prev_mode == "todas" then "original"
            elseif prev_mode == "original" then "mundo"
            else "quatro"
        state.wheel_mode = modo
        vise.storage.set("wheel_mode", modo)
        MAX_WHEEL_STATIONS = if modo == "todas" or modo == "mundo" then #WHEEL_SLOT_ORDER
            elseif modo == "quatro" then 4
            else 0
        local g: any = (vise :: any).gameui
        -- Sempre desliga todos os slots antes de remontar o modo escolhido; as texturas
        -- `vw_slot_1..16` ficam estacionadas na tabela de 16 vagas e sao sobrescritas in-place.
        for i = 1, #WHEEL_SLOT_ORDER do
            local sl = wheel_slot_at(i)
            local b = wheel_by_slot[sl]
            if b ~= nil then
                if b.stock_hash ~= 0 then
                    pcall(vise.native.call, "VISE::_CLEAR_TEXT_LABEL", "u32->b", b.stock_hash)
                    wheel_by_hash[b.stock_hash] = nil
                end
                if b.stock_name ~= nil and type(g) == "table" and type(g.picture_bind) == "function" then
                    pcall(g.picture_bind, vise.mm3_64(WHEEL_PICTURE_NAME_FIX[b.stock_name] or b.stock_name), nil)
                end
                wheel_by_slot[sl] = nil
            end
        end
        Guard.pic_err_logged = nil
        emit_cmd({ action = "set_wheel_meta", hashes = {} })
        if MAX_WHEEL_STATIONS > 0 then
            wheel_setup_done = false
            wheel_retry_timer = 0.25
            Guard.pic_retry_left = 15
            Guard.pic_retry_timer = 1.0
        else
            wheel_setup_done = true
        end
        -- Outra aba, outra lista: comeca na radio que esta tocando ou na primeira.
        selected_idx = 1
        scroll_row = 0
        for i, st in ipairs(visible_stations()) do
            if st.id == state.active_station then
                selected_idx = i
                break
            end
        end
        last_sent_scroll_row = -1 -- outra lista: manda a posicao da fileira de novo
        emit_ui_state()
        ensure_selection_bounds()
    elseif key_pressed("D") then
        emit_cmd({ action = "toggle_dj", notify = true })
    elseif key_pressed("I") then
        emit_cmd({ action = "toggle_smart_radio", notify = true })
    elseif key_pressed("R") then
        if in_vehicle and current_veh_model ~= "" then
            emit_cmd({ action = "toggle_rare_vehicle", model = current_veh_model, label = current_veh_model })
        else
            emit_cmd({
                action = "show_toast",
                title = "Carro Raro [R]",
                subtitle = "Entre em um carro primeiro para marcar!",
                accent = "#f59e0b",
            })
        end
    elseif key_pressed("F11") then
        Guard.wheel_slot_tile = nil
        Guard.pic_err_logged = nil
        if MAX_WHEEL_STATIONS > 0 then
            for _, b in pairs(wheel_by_slot) do
                b.pic_key = nil
            end
            Guard.pic_retry_left = 10
            Guard.pic_retry_timer = 1.5
        end
        Guard.rescan_pending = MAX_WHEEL_STATIONS > 0
        emit_cmd({ action = "rescan" })
    end
end

-- ---------------------------------------------------------------------------
-- HUD Rendering (render thread ONLY — 100% TrueType Live Canvases, zero stalls!)
-- ---------------------------------------------------------------------------

local function draw_toast(vw: number, vh: number)
    if toast_timer <= 0 or toast_canvas == nil then
        return
    end
    local alpha = clamp(toast_timer / 0.5, 0.0, 1.0)
    local scale = clamp(vh / 1080.0, 0.85, 1.45)
    -- tamanho original da imagem = texto nitido
    local w = toast_canvas.w
    local h = toast_canvas.h
    local x = vw - w - math.floor(28 * scale)
    local y = math.floor(28 * scale)
    if grid_open then
        -- Com o F3 aberto o aviso fica no centro, logo acima do painel (antes nem aparecia).
        x = math.floor((vw - w) / 2)
        y = math.max(math.floor(8 * scale), (Guard.panel_y or 0) - h - math.floor(12 * scale))
    end
    vise.ui.canvas_draw(toast_canvas.id, x, y, w, h, 1, 1, 1, alpha)
end

local function draw_grid(vw: number, vh: number)
    local scale = if vh >= 1000 and vh <= 1160 then 1.0 else clamp(vh / 1080.0, 0.85, 1.50)
    local vis = visible_stations()
    local vis_rows = current_visible_rows(#vis)
    local panel_w = math.min(vw - math.floor(64 * scale), math.floor(1024 * scale))
    local hdr_ratio = if header_canvas ~= nil and header_canvas.w > 0 then header_canvas.h / header_canvas.w else 300.0 / 1024.0
    local ftr_ratio = if footer_canvas ~= nil and footer_canvas.w > 0 then footer_canvas.h / footer_canvas.w else 88.0 / 1024.0
    local header_h = math.floor(panel_w * hdr_ratio)
    local footer_h = math.floor(panel_w * ftr_ratio)
    local outer_pad = math.floor(22 * scale)
    local grid_top_gap = math.floor(14 * scale)
    local gap = math.floor(12 * scale)

    local inner_w = panel_w - outer_pad * 2
    local tile_size = math.floor((inner_w - gap * (GRID_COLS - 1)) / GRID_COLS)
    local max_tile = math.floor((vh - header_h - footer_h - outer_pad * 2 - grid_top_gap - gap * (vis_rows - 1) - math.floor(84 * scale)) / vis_rows)
    if tile_size > max_tile then
        tile_size = math.max(130, max_tile)
        inner_w = tile_size * GRID_COLS + gap * (GRID_COLS - 1)
        panel_w = inner_w + outer_pad * 2
        header_h = math.floor(panel_w * hdr_ratio)
        footer_h = math.floor(panel_w * ftr_ratio)
    end

    Guard.want_tile = clamp(tile_size, 96, 236)
    local grid_h = tile_size * vis_rows + gap * (vis_rows - 1)
    local panel_h = header_h + grid_top_gap + grid_h + outer_pad + footer_h
    local px = math.floor((vw - panel_w) / 2)
    local py = math.floor((vh - panel_h) / 2)
    Guard.panel_y = py
    -- 1 pixel da imagem = 1 pixel da tela: so estica enquanto a imagem do tamanho certo nao chega.
    if header_canvas ~= nil and math.abs(header_canvas.w - panel_w) <= 2 then
        header_h = header_canvas.h
    end

    -- Neutral world dim + matte charcoal AAA HUD shell (zero cliché neon glows)
    vise.ui.draw_rect(0, 0, vw, vh, 0.02, 0.02, 0.03, 0.48, 0)
    vise.ui.draw_rect(px, py, panel_w, panel_h, 0.066, 0.066, 0.078, 0.96, 14 * scale)
    vise.ui.draw_rect_outline(px, py, panel_w, panel_h, 1.0, 1.0, 1.0, 0.11, 14 * scale, 1.2)

    -- Header Bar + Category Tabs (1024 x 114 Barlow Condensed + Inter + JetBrains Mono canvas)
    if header_canvas ~= nil then
        local hw = if math.abs(header_canvas.w - panel_w) <= 2 then header_canvas.w else panel_w
        vise.ui.canvas_draw(header_canvas.id, px, py, hw, header_h, 1, 1, 1, 1)
    end

    -- Station Tile Grid ("Grade de Quadradinhos")
    local grid_x = px + outer_pad
    local grid_y = py + header_h + grid_top_gap

    if not state.connected then
        vise.ui.draw_rect(grid_x, grid_y, inner_w, grid_h, 0.07, 0.075, 0.09, 0.90, 10 * scale)
        vise.ui.draw_text(
            grid_x + math.floor(24 * scale),
            grid_y + math.floor(32 * scale),
            "Conectando ao motor de audio... se demorar, confira plugins/vicewaves_audio.asi",
            0.88,
            0.88,
            0.90,
            1.0
        )
    elseif #vis == 0 then
        vise.ui.draw_rect(grid_x, grid_y, inner_w, grid_h, 0.07, 0.075, 0.09, 0.90, 10 * scale)
        vise.ui.draw_text(
            grid_x + math.floor(24 * scale),
            grid_y + math.floor(32 * scale),
            if state.wheel_mode == "mundo"
                then "Nenhuma radio ao vivo na lista. Aperte F11 para procurar de novo ou Q para trocar."
                else "Nenhuma radio do mod encontrada. Instale o pack de musicas e aperte F11.",
            0.88,
            0.88,
            0.90,
            1.0
        )
    else
        local start_idx = scroll_row * GRID_COLS + 1
        local end_idx = math.min(#vis, start_idx + GRID_COLS * vis_rows - 1)

        for idx = start_idx, end_idx do
            local st = vis[idx]
            local slot_pos = idx - start_idx
            local col = slot_pos % GRID_COLS
            local row = math.floor(slot_pos / GRID_COLS)
            local is_selected = (idx == selected_idx)
            local is_active = (state.active_station == st.id)

            local lift = if is_selected then math.floor(3 * scale) else 0
            local tx = grid_x + col * (tile_size + gap)
            local ty = grid_y + row * (tile_size + gap) - lift
            local card_alpha = if is_selected or is_active then 1.0 else 0.88

            local tile_entry = if st.cover_slot ~= nil then tile_canvases[st.cover_slot] else nil
            if tile_entry ~= nil and (tile_entry.station_id == nil or tile_entry.station_id == st.id) then
                vise.ui.canvas_draw(tile_entry.id, tx, ty, tile_size, tile_size, 1, 1, 1, card_alpha)
            else
                vise.ui.draw_rect(tx, ty, tile_size, tile_size, 0.08, 0.085, 0.10, 0.95, 10 * scale)
            end

            -- Clean console focus border: pure crisp white on selected, subtle hairline on others
            if is_selected then
                vise.ui.draw_rect_outline(tx - 1, ty - 1, tile_size + 2, tile_size + 2, 1.0, 1.0, 1.0, 0.94, 10 * scale, 2.2)
            elseif is_active then
                vise.ui.draw_rect_outline(tx, ty, tile_size, tile_size, 1.0, 1.0, 1.0, 0.36, 10 * scale, 1.4)
            else
                vise.ui.draw_rect_outline(tx, ty, tile_size, tile_size, 1.0, 1.0, 1.0, 0.10, 10 * scale, 1.0)
            end
        end

        -- Fina barra horizontal embaixo da fileira quando ha mais radios para os lados
        local total_rows = math.ceil(#vis / GRID_COLS)
        if total_rows > vis_rows then
            local sb_h = math.max(3, math.floor(4 * scale))
            local sb_y = grid_y + grid_h + math.floor(8 * scale)
            vise.ui.draw_rect(grid_x, sb_y, inner_w, sb_h, 1.0, 1.0, 1.0, 0.10, sb_h / 2)
            local thumb_w = math.max(math.floor(48 * scale), math.floor(inner_w * (vis_rows / total_rows)))
            local max_scroll = total_rows - vis_rows
            local thumb_x = grid_x + math.floor((inner_w - thumb_w) * (scroll_row / math.max(1, max_scroll)))
            vise.ui.draw_rect(thumb_x, sb_y, thumb_w, sb_h, 1.0, 1.0, 1.0, 0.45, sb_h / 2)
        end
    end

    -- Footer Bar (1024 x 116 Inter + JetBrains Mono canvas)
    local fy = py + panel_h - footer_h
    if footer_canvas ~= nil then
        local near = math.abs(footer_canvas.w - panel_w) <= 2
        vise.ui.canvas_draw(
            footer_canvas.id,
            px,
            fy,
            if near then footer_canvas.w else panel_w,
            if near then footer_canvas.h else footer_h,
            1,
            1,
            1,
            1
        )
    end

    -- Centered TrueType Favorite / Replace Car Slot Modal (560 x 392)
    if slot_modal_open then
        vise.ui.draw_rect(0, 0, vw, vh, 0.01, 0.01, 0.02, 0.68, 0)
        if modal_canvas ~= nil then
            local mw = modal_canvas.w
            local mh = modal_canvas.h
            local mx = math.floor((vw - mw) / 2)
            local my = math.floor((vh - mh) / 2)
            vise.ui.canvas_draw(modal_canvas.id, mx, my, mw, mh, 1, 1, 1, 1)
        end
    end
end

-- ---------------------------------------------------------------------------
-- Lifecycle wiring
-- ---------------------------------------------------------------------------

if not vise.ui.available() then
    vise.log("ViceWaves: overlay desativado; defina enable_overlay = true no vise.ini")
end

vise.ui.on_hud(function()
    local vw, vh = vise.ui.viewport_size()
    if vw <= 0 or vh <= 0 then
        return
    end
    Guard.want_scale = if vh >= 1000 and vh <= 1160 then 1.0 else clamp(vh / 1080.0, 0.85, 1.50)
    if Guard.want_tile == nil then
        -- Mesma conta do draw_grid: as capas ja nascem no tamanho certo antes do primeiro F3.
        local s: number = Guard.want_scale
        local inner = math.min(vw - math.floor(64 * s), math.floor(1024 * s)) - math.floor(22 * s) * 2
        Guard.want_tile = clamp(math.floor((inner - math.floor(12 * s) * (GRID_COLS - 1)) / GRID_COLS), 96, 236)
    end
    if grid_open then
        draw_grid(vw, vh)
        if not slot_modal_open then
            draw_toast(vw, vh)
        end
    else
        Wx.draw_badge(vw, vh)
        draw_toast(vw, vh)
    end
end)

local last_tick_err = ""
local function log_tick_err(stage: string, err: any)
    local msg = stage .. ": " .. tostring(err)
    if msg ~= last_tick_err then
        last_tick_err = msg
        vise.log("ViceWaves [aviso recuperado] " .. msg)
    end
end

-- ---------------------------------------------------------------------------
-- Pausa do jogo enquanto o F3 esta aberto
-- O mundo desacelera para 1% (SET_TIME_SCALE 0 trava o jogo: o proprio VISE documenta o piso de
-- 0.01) e os controles de acao ficam desligados, para cliques e teclas do F3 nao baterem no jogo.
-- So mexemos no que ligamos: fechou o F3 (ou o mod descarregou), volta a 1.0.
-- ---------------------------------------------------------------------------
local GAME_PAUSE_SCALE = 0.01
local game_paused_by_us = false

-- Controles de acao do jogo (hashes do build 1.0.2.1, os mesmos que o kit de UI do VISE bloqueia).
local PAUSE_BLOCK_CONTROLS: { number } = {
    0x4CF871D0, 0x972F8D1E, 0xAC4BD4F1, -- celular, roda de personagem, roda de menu
    0x07CE1E61, 0xF84FA74F, 0xB2F377E8, 0xE30CD707, -- atacar, mirar, corpo a corpo, recarregar
    0x9469BE68, 0xD0842EDF, 0xF78D7337, 0xCEE12B50, -- sacar arma, trocar arma, habilidade
    0xD9D0E1C0, 0x8FFC75D6, 0xDE794E3E, 0xDB096B85, 0x06052D11, -- pular, correr, cobertura, agachar, mergulho
    0xCEFD9220, 0xFEFAB9B4, 0x63A0D258, 0x65D24C98, 0x889A626F, -- entrar/sair do carro, buzina, freio de mao, arma do veiculo
    0x7DCA9C75, 0xB73BCA77, 0xF19BE385, 0xF6BB7378, 0x424BD2D2, -- falar, contexto, interagir
}

local function set_game_time_scale(scale: number): boolean
    if not vise.native.available() then
        return false
    end
    return pcall(vise.native.call, "MISC::SET_TIME_SCALE", "f32->", scale)
end

local function sync_game_pause()
    if not vise.native.available() then
        return
    end
    if grid_open then
        if not game_paused_by_us then
            if set_game_time_scale(GAME_PAUSE_SCALE) then
                game_paused_by_us = true
            end
        end
        for _, h in ipairs(PAUSE_BLOCK_CONTROLS) do
            pcall(vise.native.call, "PAD::DISABLE_CONTROL_ACTION", "i32,u32,b->", 0, h, false)
        end
    elseif game_paused_by_us then
        if set_game_time_scale(1.0) then
            game_paused_by_us = false
        end
    end
end

vise.on_tick(function(dt: number)
    ui_pulse_time += dt
    if toast_timer > 0 then
        toast_timer = math.max(0, toast_timer - dt)
    end
    if manual_toast_allow_timer > 0 then
        manual_toast_allow_timer = math.max(0, manual_toast_allow_timer - dt)
    end

    -- Always process F3 / F8 input first inside pcall so controls can NEVER freeze!
    local ok_in, err_in = pcall(handle_input)
    if not ok_in then
        log_tick_err("input", err_in)
    end

    local ok_gp, err_gp = pcall(sync_game_pause)
    if not ok_gp then
        log_tick_err("game_pause", err_gp)
    end

    local ok_br, err_br = pcall(poll_memory_bridge)
    if not ok_br then
        log_tick_err("bridge", err_br)
    end

    local ok_ui, err_ui = pcall(sync_one_ui_surface)
    if not ok_ui then
        log_tick_err("ui_sync", err_ui)
    end

    if state.connected and Guard.send_ui_state then
        -- O plugin nasce em "4 radios"; sem isto a fileira ficava sem capas ate a roda carregar.
        Guard.send_ui_state = nil
        pcall(emit_ui_state)
    end
    if not state.connected then
        sync_retry_timer -= dt
        if sync_retry_timer <= 0 then
            sync_retry_timer = 1.5
            pcall(vise.events.emit, "vicewaves:cmd", { action = "sync" })
        end
    end

    local ok_gs, err_gs = pcall(poll_game_state, dt)
    if not ok_gs then
        log_tick_err("game_state", err_gs)
    end

    local ok_rn, err_rn = pcall(Wx.tick, dt)
    if not ok_rn then
        log_tick_err("rain", err_rn)
    end
end)

vise.on_unload(function(reason: string)
    -- nao deixa o clima preso em chuva se o mod descarregar
    pcall(Wx.finish, "descarregou")
    if game_paused_by_us then
        -- nunca deixa o jogo em camera lenta se o mod descarregar com o F3 aberto
        set_game_time_scale(1.0)
        game_paused_by_us = false
    end
    if header_canvas ~= nil then
        pcall(vise.ui.canvas_destroy, header_canvas.id)
        header_canvas = nil
    end
    if footer_canvas ~= nil then
        pcall(vise.ui.canvas_destroy, footer_canvas.id)
        footer_canvas = nil
    end
    if toast_canvas ~= nil then
        pcall(vise.ui.canvas_destroy, toast_canvas.id)
        toast_canvas = nil
    end
    if modal_canvas ~= nil then
        pcall(vise.ui.canvas_destroy, modal_canvas.id)
        modal_canvas = nil
    end
    for _, entry in pairs(tile_canvases) do
        pcall(vise.ui.canvas_destroy, entry.id)
    end
    tile_canvases = {}
    if reason ~= "shutdown" then
        set_frontend_radio_mute(false)
        set_world_emitter_mute(false)
        release_entity_radios(true)
        pcall(neighbor_stop_now)
        -- O plugin continua carregado: tira dele os nomes e vagas antes de libera-los aqui, para a
        -- roda do jogo nunca consultar um texto que ja nao existe.
        emit_cmd({ action = "set_wheel_meta", hashes = {}, song_hash = 0, artist_hash = 0 })
        local g: any = (vise :: any).gameui
        if type(g) == "table" and type(g.text_key_release) == "function" then
            if active_song_key_hash ~= 0 then
                pcall(g.text_key_release, active_song_key_hash)
                active_song_key_hash = 0
            end
            if active_artist_key_hash ~= 0 then
                pcall(g.text_key_release, active_artist_key_hash)
                active_artist_key_hash = 0
            end
        end
        for _, binding in pairs(wheel_by_slot) do
            if binding.stock_name ~= nil and type(g) == "table" and type(g.picture_bind) == "function" then
                pcall(g.picture_bind, vise.mm3_64(WHEEL_PICTURE_NAME_FIX[binding.stock_name] or binding.stock_name), nil)
            end
            if binding.vise_id > 0 and type(g) == "table" and type(g.radio) == "table" and type(g.radio.station_remove) == "function" then
                pcall(g.radio.station_remove, binding.vise_id)
            end
            if binding.stock_hash ~= 0 then
                pcall(vise.native.call, "VISE::_CLEAR_TEXT_LABEL", "u32->b", binding.stock_hash)
            end
        end
        if type(g) == "table" and type(g.picture_release) == "function" then
            for _, pic_key in pairs(loaded_wheel_pics) do
                pcall(g.picture_release, pic_key)
            end
        end
        loaded_wheel_pics = {}
        Guard.wheel_slot_tile = nil
    end
    if reason == "removed" or reason == "shutdown" then
        emit_cmd({ action = "stop" })
    end
end)

vise.log("ViceWaves v0.7.6 carregado! Aperte F3 (ou LB + D-Pad Cima) para abrir a grade de estacoes e podcasts.")
