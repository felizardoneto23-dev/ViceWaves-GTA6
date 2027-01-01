--!strict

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

local GRID_COLS = 6
local MAX_VISIBLE_ROWS = 1
local WHEEL_SLOT_ORDER: { number } = { 20, 19, 18, 17, 16, 15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 21 }
local WHEEL_PUBLISH_MIN_SLOT = 99
local MAX_WHEEL_STATIONS = if vise.storage.get("wheel_mode") == "todas" or vise.storage.get("wheel_mode") == "mundo"
	then #WHEEL_SLOT_ORDER
	elseif vise.storage.get("wheel_mode") == "original" then 0
	else 4
local WHEEL_PICTURE_NAME_FIX: { [string]: string } = {
	radio_kaleidoscope_fm = "radio_kaleidoscope",
	radio_leonida_jazz_radio = "radio_leonida_jazz",
	radio_wwfm = "radio_worldwide_fm",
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
local f3_section = "radio"
local extras_idx = 1
local extras_scroll = 0
local smart_trunk_mode = "manual"
local extra_tile_gens: { number } = {}
if vise.events and vise.events.on then
	vise.events.on("smart_trunk:state", function(d: any)
		if type(d) == "table" and (d.mode == "off" or d.mode == "manual" or d.mode == "auto") then
			smart_trunk_mode = d.mode
		end
	end)
end
local slot_modal_idx = 4
local categories: { string } = { "Todas" }
local active_category_idx = 1
local mod_enabled = vise.storage.get("mod_enabled") ~= false -- default: true
local car_only = vise.storage.get("car_only") ~= false -- default: true (car radio)
local mission_original_sound = vise.storage.get("mission_original_sound") ~= false
local club_yielded_to_mission = false
local Wx: any = {
	boost = vise.storage.get("rain_boost") ~= false,
	varied_login = vise.storage.get("varied_login") ~= false,
	login_applied = false,
	raw_loading = true,
	raw_faded = true,
	screen_fading_in = false,
	saw_loading = false,
	login_target_h = -1,
	login_target_m = 0,
	login_lock_secs = 0.0,
	mission_saved_preset = "",
	mission_restore_cd = 0.0,
	mission_ok = false, -- o jogador confirmou que quer mudar o clima desta missao
	ask_t = 0.0, -- tempo que a pergunta ainda fica na tela
	time_idx = 0,
	STEP_AUTO = 60.0,
	STEP_QUICK = 34.0, -- a musica chamou: a chuva precisa chegar antes de ela acabar
	STEP_MANUAL = 24.0, -- F6
	SELECT_COMMIT_SECS = 2.0, -- parou de clicar por 2 s: vale a ultima escolha
	active = false,
	cur_preset = "clear",
	goal = "clear", -- para onde o ceu esta indo
	step = nil, -- degrau em andamento
	rest = 0.0, -- tempo desde que o ultimo degrau acabou
	hold = 25.0, -- espera depois de carregar o jogo ou sair de missao
	take_wait = 0.0,
	spell = nil, -- pedido que passa na frente do roteiro do dia (musica, seca, chuva demais)
	song = "",
	song_t = 0.0,
	song_cd = 0.0,
	dry_now = 300.0,
	wet_run = 0.0,
	fog_run = 0.0,
	save_cd = 300.0,
	rain = 0.0,
	rain_cd = 0.0,
	apply_cd = 0.0,
	sea_cd = 0.0,
	cur_beaufort = 1.0,
	from_beaufort = 1.0,
	last_beaufort_i = -1,
	cur_wind = 2.0,
	from_wind = 2.0,
	sent_wind = -1.0,
	cur_puddle = 0.0,
	sent_puddle = -1.0,
	manual_preset = "",
	manual_idx = 1,
	pending_id = "",
	pending_timer = 0.0,
	last_clock_mins = -1,
	lightning_timer = 0.0,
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
local last_game_timer: number? = nil
local game_timer_frozen_secs = 0.0
local Guard: any = { SECS = 3.0, last_elapsed = -1.0, last_track = -1, stalled_secs = 0.0, tripped = false, hit_at = -99.0, hit_ref_at = 0.0, menu_music = vise.storage.get("menu_music") == true, menu_music_sent = false, storm_sky = vise.storage.get("storm_sky") ~= false, no_heat_haze = vise.storage.get("no_heat_haze") ~= false, weather_fx_sent = false }
Guard.frame, Guard.clock, Guard.memo, Guard.st_known, Guard.st_next = 0, 0.0, {}, {}, {}
function Guard.ask(name: string, sig: string, h: any, secs: number?): (boolean, any)
	local m = Guard.memo[name]
	if m == nil then
		m = { f = -1, at = -1.0 }
		Guard.memo[name] = m
	elseif m.h == h and (m.f == Guard.frame or (secs ~= nil and Guard.clock - m.at < secs and Guard.clock >= m.at)) then
		return m.ok, m.v
	end
	local ok, v
	if h ~= nil then
		ok, v = pcall(vise.native.call, name, sig, h)
	else
		ok, v = pcall(vise.native.call, name, sig)
	end
	m.f, m.at, m.h, m.ok, m.v = Guard.frame, Guard.clock, h, ok, v
	return ok, v
end

Guard.doors_seen, Guard.doors_n = {}, 0
function Guard.is_boat(veh: string, class: any): boolean
	local ok_m, model = pcall(vise.native.call, "ENTITY::GET_ENTITY_MODEL", "h->u64", veh)
	if ok_m and model ~= nil then
		local ok_b, boat = pcall(vise.native.call, "VEHICLE::IS_THIS_MODEL_A_BOAT", "u64->b", model)
		if ok_b and boat == true then
			return true
		end
	end
	return class == 14
end
Guard.boats, Guard.boats_n = {}, 0
function Guard.boat_at(c: any): boolean
	local b: any = Guard.boats[c[19]]
	if b ~= nil and Guard.clock - b[1] < 4.0 then
		return b[2]
	end
	if b == nil then
		Guard.boats_n += 1
		if Guard.boats_n > 24 then
			Guard.boats, Guard.boats_n = {}, 1
		end
	end
	local veh = Guard.vehicle_at(c)
	local found = veh ~= nil and Guard.is_boat(veh, nil)
	if found and (b == nil or not b[2]) then
		vise.log("ViceWaves rua: barco " .. c[19] .. " fica mudo")
	end
	Guard.boats[c[19]] = { Guard.clock, found }
	return found
end
function Guard.doors(veh: string): any
	local now = Guard.clock
	local d: any = Guard.doors_seen[veh]
	if d ~= nil and now - d.at < 0.066 then
		return d
	end
	if d == nil then
		Guard.doors_n += 1
		if Guard.doors_n > 6 then -- carros antigos: esquece todos e recomeca
			Guard.doors_seen, Guard.doors_n = {}, 1
		end
		local ok_cls, cls = pcall(vise.native.call, "VEHICLE::GET_VEHICLE_CLASS", "h->i32", veh)
		local ok_conv, is_conv = pcall(vise.native.call, "VEHICLE::IS_VEHICLE_A_CONVERTIBLE", "h,b->b", veh, false)
		d = {
			at = 0.0, open = 0.0, ratio = {}, gone = {},
			bare = ok_cls and type(cls) == "number" and (cls == 8 or cls == 13 or cls == 14),
			conv = ok_conv and is_conv == true,
			boat = Guard.is_boat(veh, ok_cls and cls),
		}
		Guard.doors_seen[veh] = d
	end
	d.at = now
	if d.bare then
		d.open = 1.0
	end
	local open = 0.0
	for _, door in ipairs({ 0, 1, 2, 3, 5 }) do -- 4 e o capo: nao deixa som sair da cabine
		local ok_da, ratio = pcall(vise.native.call, "VEHICLE::GET_VEHICLE_DOOR_ANGLE_RATIO", "h,i32->f32", veh, door)
		local ok_dd, dmg = pcall(vise.native.call, "VEHICLE::IS_VEHICLE_DOOR_DAMAGED", "h,i32->b", veh, door)
		d.ratio[door] = if ok_da and type(ratio) == "number" then math.clamp(ratio, 0.0, 1.0) else 0.0
		d.gone[door] = ok_dd and dmg == true
		if d.ratio[door] > 0.02 then
			open = math.max(open, d.ratio[door] * (if door == 5 then 0.85 else 0.92))
		end
		if d.gone[door] then
			open = math.max(open, 0.85)
		end
	end
	if d.bare then
		return d
	end
	if d.conv then
		local ok_rs, rs = pcall(vise.native.call, "VEHICLE::GET_CONVERTIBLE_ROOF_STATE", "h->i32", veh)
		if ok_rs and type(rs) == "number" and (rs == 1 or rs == 2 or rs == 3) then
			open = math.max(open, 0.90)
		end
	end
	local ok_wi, intact = pcall(vise.native.call, "VEHICLE::ARE_ALL_VEHICLE_WINDOWS_INTACT", "h->b", veh)
	if ok_wi and intact == false then
		open = math.min(1.0, open + 0.25)
	end
	d.open = math.clamp(open, 0.0, 1.0)
	return d
end
function state.veh_openness(veh: string?): number
	if veh == nil or not vise.native.handle_valid(veh) then
		return 0.0
	end
	return Guard.doors(veh).open
end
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

local PORTABLE_SPEAKER_RANGE = 45.0 -- o volume cai pela curva do jogo (Guard.game_gain)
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

local STOCK_RADIO_CANDIDATES: { string } = {
	"radio_afrobank_fm", "radio_back_country", "radio_the_chamber", "radio_circoloco",
	"radio_cocoteo_fm", "radio_dirty_south_classics", "radio_emotion", "radio_flash_fm",
	"radio_gloriana_blues", "radio_honey_fm", "radio_kaleidoscope_fm", "radio_leonida_jazz_radio",
	"radio_la_ola", "radio_on_u", "radio_stockyard_fm", "radio_symphony_fm",
	"radio_the_wipe", "radio_vcrr", "radio_vice_city_fm", "radio_v_rock",
	"radio_wktt", "radio_wwfm",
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

local muted_radio_entities: { [string]: boolean } = {}
local touched_radio_entities: { [string]: boolean } = {}

local function mute_entity_radio(h: string?)
	if h == nil or not vise.native.handle_valid(h) then
		return
	end
	touched_radio_entities[h] = true
	muted_radio_entities[h] = true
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
local FRONTEND_RADIO_DISABLED_FLAG = 3
local active_song_key_hash = 0
local active_artist_key_hash = 0
local logged_text_key_once = false
local native_label = { song = "", artist = "", hash = -1 }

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


local function clamp(v: number, lo: number, hi: number): number
	if v < lo then
		return lo
	end
	if v > hi then
		return hi
	end
	return v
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

function Guard.unbind_all_pics(g: any)
	emit_cmd({ action = "set_wheel_meta", pic_binds = {} })
	if type(g) == "table" and type(g.picture_bind) == "function" then
		local done: { [string]: boolean } = {}
		if type(Guard.pic_bound) == "table" then
			for _, name in pairs(Guard.pic_bound) do
				if type(name) == "string" and not done[name] then
					done[name] = true
					pcall(g.picture_bind, vise.mm3_64(name), nil)
				end
			end
		end
		for _, b in pairs(wheel_by_slot) do
			if b.stock_name ~= nil then
				local name = WHEEL_PICTURE_NAME_FIX[b.stock_name] or b.stock_name
				if not done[name] then
					done[name] = true
					pcall(g.picture_bind, vise.mm3_64(name), nil)
				end
			end
		end
	end
	Guard.pic_bound = {}
	Guard.pic_win_center = -1
	Guard.pic_bound_n = 0
end
function Guard.sync_pic_window(g: any, center: number?, force: boolean?): number
	local pairs_hex: { string } = {}
	local cands: { WheelSlotBinding } = {}
	for _, b in pairs(wheel_by_slot) do
		if b.pic_key ~= nil and b.stock_name ~= nil then
			local pname = WHEEL_PICTURE_NAME_FIX[b.stock_name :: string] or (b.stock_name :: string)
			table.insert(pairs_hex, vise.mm3_64(pname) .. "=" .. tostring(b.pic_key))
			table.insert(cands, b)
		end
	end
	table.sort(cands, function(a, b)
		return a.wheel_pos < b.wheel_pos
	end)
	emit_cmd({ action = "set_wheel_meta", pic_binds = pairs_hex })
	if type(g) == "table" and type(g.picture_bind) == "function" then
		local want: { [number]: WheelSlotBinding } = {}
		for i = 1, math.min(16, #cands) do
			local b = cands[i]
			want[b.slot] = b
		end
		if type(Guard.pic_bound) ~= "table" then
			Guard.pic_bound = {}
		end
		for sl, name in pairs(Guard.pic_bound) do
			if want[sl] == nil then
				pcall(g.picture_bind, vise.mm3_64(name), nil)
				Guard.pic_bound[sl] = nil
			end
		end
		for sl, b in pairs(want) do
			local pname = WHEEL_PICTURE_NAME_FIX[b.stock_name :: string] or (b.stock_name :: string)
			if Guard.pic_bound[sl] ~= pname or force then
				if bind_wheel_picture(g, b.stock_name :: string, b.pic_key) then
					Guard.pic_bound[sl] = pname
				end
			end
		end
	end
	Guard.pic_bound_n = #pairs_hex
	return #pairs_hex
end

Guard.voices = vise.storage.get("som_por_carro") == true -- [V] no F3: cada carro com seu som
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
		wheel_mode = state.wheel_mode,
		car_voices = Guard.voices,
		f3_section = f3_section,
		extras_idx = extras_idx - 1,
		wx_boost = Wx.boost,
		storm_sky = Guard.storm_sky == true,
		no_heat_haze = Guard.no_heat_haze == true,
		menu_music = Guard.menu_music == true,
		varied_login = Wx.varied_login == true,
		immersion_mode = if not Guard.im.on then "off" elseif Guard.feel.tremor then "all" else "no_rumble",
		smart_trunk_mode = smart_trunk_mode,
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

local function ui_px(v: number): number
	return math.floor((v * math.floor(state.ui_scale * 1000 + 0.5) + 500) / 1000)
end

local function request_ui_size()
	local want: number? = Guard.want_scale
	local tile: number? = Guard.want_tile
	if not state.connected or want == nil or tile == nil then
		return
	end
	if Guard.ui_low then
		want = 1.0
	end
	-- O VISE recusa canvas acima de 1024 px por lado, e o topo ja nasce com 1024.
	local scale = clamp(want :: number, 0.85, 1.0)
	if math.abs(scale - state.ui_scale) < 0.0015 and tile == Guard.tile_px then
		return
	end
	if ui_pulse_time - (Guard.size_asked_at or -9.0) < 1.0 then
		return
	end
	Guard.size_asked_at = ui_pulse_time
	emit_cmd({ action = "set_ui_scale", scale = scale, tile = tile })
end

local function note_ui_failure()
	Guard.up = nil
	Guard.ui_fails = (Guard.ui_fails or 0) + 1
	if Guard.ui_fails >= 60 and not Guard.ui_low then
		Guard.ui_low = true
		Guard.ubuf = nil
		vise.log("ViceWaves F3: faltou memoria para a imagem nitida; usando a menor nesta sessao")
	end
end

local function upload_rgba_surface(
	existing: CanvasSlot?,
	addr_hex: any,
	w: number,
	h: number,
	target_gen: number,
	keep: string?,
	from_hud: boolean?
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
		pcall(vise.ui.canvas_destroy, existing.id)
		existing = nil
	end
	local cid: number? = if not fresh then (existing :: CanvasSlot).id else vise.ui.canvas_create(w, h)
	if cid == nil then
		if not from_hud and not Guard.hud_canvas_upload then
			-- PengVIn (Linux): canvas_create/update so valem em on_hud.
			Guard.hud_canvas_upload = true
			Guard.up = { addr = addr_hex, gen = target_gen, w = w, h = h, off = total_bytes, buf = pixels }
			return existing
		end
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
	if not from_hud and not Guard.hud_canvas_upload then
		Guard.hud_canvas_upload = true
		Guard.up = { addr = addr_hex, gen = target_gen, w = w, h = h, off = total_bytes, buf = pixels }
		return existing
	end
	note_ui_failure()
	return existing
end

local function sync_one_ui_surface(from_hud: boolean?)
	if bridge_info == nil or not vise.ui.available() or type(vise.memory) ~= "table" then
		return
	end
	if not from_hud then
		request_ui_size()
	end

	local hdr_info = bridge_info.header_ui
	if state.header_gen > 0 and type(hdr_info) == "table" then
		if header_canvas == nil or header_canvas.gen ~= state.header_gen then
			header_canvas = upload_rgba_surface(
				header_canvas,
				hdr_info.addr,
				ui_px(hdr_info.w or 1024),
				ui_px(hdr_info.h or 300),
				state.header_gen,
				"topo",
				from_hud
			)
			return
		end
	end

	local ftr_info = bridge_info.footer_ui
	if state.footer_gen > 0 and type(ftr_info) == "table" and (grid_open or footer_canvas == nil) then
		if footer_canvas == nil or footer_canvas.gen ~= state.footer_gen then
			footer_canvas = upload_rgba_surface(
				footer_canvas,
				ftr_info.addr,
				ui_px(ftr_info.w or 1024),
				ui_px(ftr_info.h or 88),
				state.footer_gen,
				"rodape",
				from_hud
			)
			return
		end
	end

	local tst_info = bridge_info.toast_ui
	if state.toast_gen > 0 and type(tst_info) == "table" then
		if toast_canvas == nil or toast_canvas.gen ~= state.toast_gen then
			toast_canvas = upload_rgba_surface(
				toast_canvas,
				tst_info.addr,
				ui_px(tst_info.w or 400),
				ui_px(tst_info.h or 72),
				state.toast_gen,
				nil,
				from_hud
			)
			return
		end
	end

	local mdl_info = bridge_info.modal_ui
	if slot_modal_open and state.modal_gen > 0 and type(mdl_info) == "table" then
		if modal_canvas == nil or modal_canvas.gen ~= state.modal_gen then
			modal_canvas = upload_rgba_surface(
				modal_canvas,
				mdl_info.addr,
				ui_px(mdl_info.w or 560),
				ui_px(mdl_info.h or 392),
				state.modal_gen,
				nil,
				from_hud
			)
			return
		end
	end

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
				local updated = upload_rgba_surface(existing, tiles_tbl[slot + 1], dim, dim, st.tile_gen, "cartao", from_hud)
				if updated ~= nil and updated ~= existing then
					updated.station_id = st.id
					tile_canvases[slot] = updated
				end
				return true
			end
		end
		return false
	end

	if f3_section == "extras" then
		for i = 1, 7 do
			local eg = extra_tile_gens[i] or 0
			local ex = tile_canvases[i - 1]
			if eg > 0 and (ex == nil or ex.gen ~= eg or ex.station_id ~= ("__extra_" .. i)) then
				local u = upload_rgba_surface(ex, tiles_tbl[i], dim, dim, eg, "extra", from_hud)
				if u ~= nil and u ~= ex then
					u.station_id = "__extra_" .. i
					tile_canvases[i - 1] = u
				end
				return
			end
		end
		return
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


local function apply_wire_state(raw: string)
	local stations: { StationSummary } = {}
	local kv: { [string]: string } = {}
	Guard.st_next = {}

	for line in string.gmatch(raw, "[^\n]+") do
		if string.sub(line, 1, 3) == "ST|" then
			local known = Guard.st_known[line]
			if known ~= nil then
				table.insert(stations, known)
				Guard.st_next[line] = known
				continue
			end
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
				Guard.st_next[line] = stations[#stations]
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
	state.ui_scale = math.clamp(tonumber(kv["US"] or "") or 1, 0.85, 2)
	Guard.tile_px = tonumber(kv["TP"] or "") or 236
	state.modal_gen = tonumber(kv["MG"] or "") or state.modal_gen
	local eg_s = kv["EG"]
	if type(eg_s) == "string" and eg_s ~= "" then
		local i = 0
		for v in string.gmatch(eg_s, "[^,]+") do
			i += 1
			extra_tile_gens[i] = tonumber(v) or 0
		end
	end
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
	Guard.st_known = Guard.st_next
	local changed = #stations ~= #state.stations
	for i, st in ipairs(stations) do
		changed = changed or state.stations[i] ~= st -- tabela nova ou ordem nova
	end
	if changed then
		state.stations = stations
		rebuild_categories()
	end
	ensure_selection_bounds()

	if new_clubs_gen > last_seen_clubs_gen then
		last_seen_clubs_gen = new_clubs_gen
		reload_saved_clubs()
		if Guard.rescan_pending then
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

local hidden_probe_next = -1
local hidden_probe_timer = 0.0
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
		if (Guard.pic_retry_left or 0) > 0 then
			Guard.pic_retry_timer = (Guard.pic_retry_timer or 1.0) - dt
			if Guard.pic_retry_timer <= 0 then
				Guard.pic_retry_timer = 1.0
				Guard.pic_retry_left = (Guard.pic_retry_left or 1) - 1
				local g_r: any = (vise :: any).gameui
				local missing = 0
				local reloaded_any = false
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
									reloaded_any = true
									missing -= 1
								end
							end
						end
					end
					if reloaded_any then
						Guard.sync_pic_window(g_r, nil, true)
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
	Guard.wheel_total = unlocked

	local wheel_picks: { { st: StationSummary, tile_idx: number } } = {}
	local picked_ids: { [string]: boolean } = {}
	if state.wheel_mode == "mundo" then
		for idx, st in ipairs(state.stations) do
			if #wheel_picks < MAX_WHEEL_STATIONS and not picked_ids[st.id] and st.is_live then
				table.insert(wheel_picks, { st = st, tile_idx = idx - 1 })
				picked_ids[st.id] = true
			end
		end
	else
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
		if state.wheel_mode == "todas" then
			add_saved(vise.storage.get("wheel_slots_todas"))
		end
		for idx, st in ipairs(state.stations) do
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
		-- "Todas" e todas: as radios de balada e cabare entram no fim.
		for idx, st in ipairs(state.stations) do
			if state.wheel_mode == "todas" and st.club and not st.is_live and st.track_count > 0 and #wheel_picks < MAX_WHEEL_STATIONS and not picked_ids[st.id] then
				table.insert(wheel_picks, { st = st, tile_idx = idx - 1 })
				picked_ids[st.id] = true
			end
		end
	end

	local lookup = ensure_stock_hash_table()
	local registered_any = false
	local added_this_pass = false
	local ok_pics, ok_labels, added_n = 0, 0, 0
	if not wheel_stock_logged then
		wheel_stock_logged = true
		local parts: { string } = {}
		for s = 0, unlocked - 1 do
			local ok_n, h = pcall(vise.native.call, "AUDIO::GET_RADIO_STATION_NAME", "i32->u32", s)
			local hn = if ok_n and type(h) == "number" then h else 0
			table.insert(parts, string.format("%d=%s(0x%08X)", s, (if hn ~= 0 then lookup[hn] else nil) or "?", hn))
			if #parts == 11 or s == unlocked - 1 then
				vise.log("ViceWaves wheel: vagas originais " .. table.concat(parts, " "))
				table.clear(parts)
			end
		end
	end
	for i, pick in ipairs(wheel_picks) do
		local st = pick.st
		local tile_idx = pick.tile_idx
		local slot = wheel_slot_at(i)
		if wheel_by_slot[slot] == nil and not wheel_slot_refused[slot] then
			local ok_h, stock_hash = pcall(vise.native.call, "AUDIO::GET_RADIO_STATION_NAME", "i32->u32", slot)
			local hash_num = if ok_h and type(stock_hash) == "number" then stock_hash else 0
			local stock_name = if hash_num ~= 0 then lookup[hash_num] else nil

			local pic_key = load_wheel_pic(g, i, tile_idx)

			local ok_add, id_or_false, add_err
			if slot >= WHEEL_PUBLISH_MIN_SLOT then
				ok_add, id_or_false, add_err = pcall(g.radio.station_add, st.name, pic_key)
			else
				ok_add, id_or_false, add_err = hash_num ~= 0 and stock_name ~= nil, 0, "vaga sem nome conhecido"
			end
			if ok_add and type(id_or_false) == "number" then
				registered_any = true
				added_this_pass = true
				added_n += 1
				if pic_key ~= nil then
					ok_pics += 1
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
					if relabeled then
						ok_labels += 1
					end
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
				if pic_key == nil or not relabeled or stock_name == nil then
					vise.log(string.format(
						"ViceWaves wheel: [slot %d] '%s' aviso stock=%s pic=%s label=%s",
						slot,
						st.name,
						stock_name or "?",
						tostring(pic_key ~= nil),
						tostring(relabeled)
					))
				end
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
		local bound_n = Guard.sync_pic_window(g, nil, true)
		if added_n > 0 then
			vise.log(string.format(
				"ViceWaves wheel: %d estacoes prontas (%d capas carregadas, %d ativas na janela, centro=%d, rotulos=%d)",
				added_n, ok_pics, bound_n, Guard.pic_win_center or 12, ok_labels
			))
		end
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
		vise.storage.set("wheel_slots_todas", list)
		return
	end
	local prev = vise.storage.get("wheel_slots")
	if type(prev) == "table" and #prev > #list and type(vise.storage.get("wheel_slots_todas")) ~= "table" then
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
		Guard.sync_pic_window(g, binding.slot, true)
		if binding.vise_id > 0 and type(g.radio) == "table" and type(g.radio.tile_set) == "function" then
			pcall(g.radio.tile_set, binding.vise_id, pic_key)
		end
	else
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

local compute_spatial_3d
do -- bloco fechado: as variaveis daqui nao contam no limite de 200 do Luau
local OCCLUSION_PROBE_SECS = 0.25
local occlusion_failed = false
type OccState = { probe: number?, next_at: number, blocked: boolean, amount: number }
local occlusion: { [string]: OccState } = {}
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
	local target = if st.blocked then 1.0 else 0.0
	st.amount += (target - st.amount) * clamp(dt * 2.5, 0.0, 1.0)
	return st.amount
end

local function occlusion_forget(key: string)
	occlusion[key] = nil
end

local LISTENER_CAM_BLEND = 0.35
Guard.occ = 0.0
function Guard.game_gain(d: number, scale: number): number
	local s = if scale > 0.0 then scale else 1.0
	local m = if s < 1.0 then d / s elseif d <= 5.0 then d else 5.0 + (d - 5.0) / s
	if m <= 5.0 then
		return 1.0
	end
	local db = -20.0 * math.log10(m) - 8.0 + 24.954 * math.max(0.0, 1.0 - (m - 5.0) / 50.0)
	return 10.0 ^ (math.min(db, 0.0) / 20.0)
end
Guard.box = vise.storage.get("caixinha")
function Guard.box_seen(now: { number })
	local old = Guard.box
	if type(old) ~= "table" or #old ~= 8 or math.abs(old[1] - now[1]) > 100 or math.abs(old[4] - now[4]) > 1.0 or math.abs(old[7] - now[7]) > 1.0 then
		Guard.box = now
		vise.storage.set("caixinha", now)
		vise.log("ViceWaves caixinha: cortes do jogo guardados para a F10 (" .. table.concat(now, "|") .. ")")
	end
end
Guard.cars, Guard.cars_at, Guard.cars_live, Guard.ears_t = {}, -9.0, false, 0.0
Guard.own_game = false -- o carro do jogador, por fora, fica com o som do mod: aprovado no jogo em 23/12/2026
Guard.lq, Guard.hq = 0.0, 0.0
function Guard.cars_read(text: any)
	Guard.cars, Guard.cars_at = {}, Guard.clock
	for row in string.gmatch(tostring(text or ""), "[^;]+") do
		local c: any = string.split(row, "|")
		if #c == 19 then
			for i = 1, 18 do
				c[i] = tonumber(c[i]) or 0
			end
			table.insert(Guard.cars, c)
			Guard.cars_live = true
			local h = Guard.heard[c[19]]
			if h ~= nil and h[2] ~= c[4] then
				Guard.heard[c[19]] = nil -- trocaram a estacao dele, ou ja e outro carro
			end
		end
	end
end
Guard.heard, Guard.keep = {}, {}
function Guard.hear(key: string, station: string, hash: number)
	if Guard.heard[key] == nil then
		Guard.heard_n = (Guard.heard_n or 0) + 1
		if Guard.heard_n > 90 then
			Guard.heard, Guard.heard_n = {}, 1
		end
	end
	Guard.heard[key] = { station, hash }
end
function Guard.same_radio(veh: string, now: any): any
	local k = Guard.keep
	if k.veh ~= veh then
		k = { veh = veh, t = Guard.clock }
		Guard.keep = k
	end
	if now == nil then
		return nil
	end
	if not k.done then
		local ok, x, y, z = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", veh, true)
		local c = if ok and type(x) == "number" then Guard.car_at(x, y, z) else nil
		k.done = c ~= nil or Guard.clock - k.t > 1.0 or state.mission_active == true
		local h = c ~= nil and state.mission_active ~= true and Guard.heard[c[19]]
		if h and h[2] == now.stock_hash and h[1] ~= now.station_id then
			for _, b in pairs(wheel_by_slot) do
				if b.station_id == h[1] and b.stock_hash ~= 0 then
					k.from, k.to = now.stock_hash, b
					local done, res = pcall(vise.native.call, "AUDIO::_CHANGE_ENTITY_RADIO_STATION", "h,u32,b,b->b", veh, b.stock_hash, true, false)
					vise.log("ViceWaves carro: continua em " .. h[1] .. " (jogo: " .. tostring(done and res) .. ")")
				end
			end
		end
	end
	if k.to ~= nil then
		if now.stock_hash == k.from then
			return k.to
		end
		k.to = nil -- o jogo ja trocou, ou o jogador girou a roda
	end
	return now
end
function Guard.car_at(x: number, y: number, z: number): any
	local best, best_d = nil, 12.0
	if Guard.clock - Guard.cars_at < 0.6 then
		for _, c in ipairs(Guard.cars) do
			local d = (c[1] - x) ^ 2 + (c[2] - y) ^ 2 + (c[3] - z) ^ 2
			if d < best_d then
				best, best_d = c, d
			end
		end
	end
	return best
end
function Guard.car_gain(c: any, d: number): number
	return 0.7 * 10.0 ^ (math.min(c[7], 3.0) / 20.0) * Guard.game_gain(d, c[18]) * (1.0 - Guard.occ * 0.40)
end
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
		local k = if occ_key == "npc_car" and dist > 4.0 then 1.0 - 3.0 / dist else 1.0
		local occ = occlusion_amount(occ_key, lx, ly, lz, lx + dx * k, ly + dy * k, lz + dz * k, occ_ignore, dt or 0.016)
		Guard.occ = occ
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
			for pass = 1, 2 do
			local tema = if pass == 2 then Guard.night_here(c.x, c.y) else nil
			if tema ~= nil then
				return tema
			end
			for _, slot in ipairs(c.schedule) do
				local own_day = type(slot) == "table" and type(slot.days) == "table" and #slot.days > 0
				if own_day == (pass == 1) and type(slot) == "table" and type(slot.station_id) == "string" and club_station_playable(slot.station_id) then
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
	end
	local tema = Guard.night_here(c.x, c.y)
	if tema ~= nil then
		return tema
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

local NEARBY_SPEECH_SCAN_SECS = 0.25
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
local AMBIENT_SPEECH_MAX_DIST = 5.0

local CAR_EXTERIOR_RANGE = 16.0
local CAR_EXTERIOR_GAIN = 0.20
local CAR_EXTERIOR_MUFFLE = 0.62 -- corta acima de ~1,6 kHz: sobra o grave abafado da lataria
function Guard.car_reach(open: number): number
	return CAR_EXTERIOR_RANGE + open * 18.0
end
function Guard.car_outside(open: number, g: number, m: number): (number, number)
	local floor = clamp(CAR_EXTERIOR_MUFFLE * (1.0 - open * 0.78), 0.12, CAR_EXTERIOR_MUFFLE)
	return g * (CAR_EXTERIOR_GAIN + open * 0.38), clamp(floor + m * 0.35, floor, 0.92)
end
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

local function compute_dialogue_duck(dt: number, ped: string?, veh: string?): number
	local target = 1.0
	local hold_req = 0.0
	local speech_source = ""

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
	local moving_away = false
	if veh ~= nil then
		local ok_mv, mv = Guard.ask("ENTITY::GET_ENTITY_SPEED", "h->f32", veh)
		moving_away = ok_mv and type(mv) == "number" and mv > 7.0
	end
	local voice_recent = voice_quiet_secs < (if moving_away then 1.5 else 3.5)

	-- ou em carro em movimento durante a cutscene).
	local ok_cs, cs_on = Guard.ask("ANIMSCENE::_IS_CUTSCENE_PLAYING", "->b")
	local ok_gc, gc_on = Guard.ask("CAMERA::IS_GAMEPLAY_CAM_RENDERING", "->b")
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
	local active_h = 0
	if mod_enabled and state.active_station ~= nil then
		for _, b in pairs(wheel_by_slot) do
			if b.station_id == state.active_station and b.stock_hash ~= 0 then
				active_h = b.stock_hash
				break
			end
		end
	end

	if song_txt == native_label.song and artist_txt == native_label.artist and active_h == native_label.hash then
		return
	end
	native_label.song = song_txt
	native_label.artist = artist_txt
	native_label.hash = active_h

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

	if active_h == 0 then
		song_txt = ""
		artist_txt = ""
	end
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
		active_hash = active_h,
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
	end
	Guard.unbind_all_pics(g)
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
			end
		end
		if binding.stock_hash ~= 0 then
			pcall(vise.native.call, "VISE::_SET_TEXT_LABEL", "u32,buf->b", binding.stock_hash, make_nul_buf(binding.station_name))
			table.insert(hashes, binding.stock_hash)
		end
	end
	if #hashes > 0 then
		Guard.sync_pic_window(g, nil, true)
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
	local ok_fi, fading_in = pcall(vise.native.call, "CAMERA::IS_SCREEN_FADING_IN", "->b")

	local raw_loading = (ok_l1 and load_act == true)
		or (ok_l2 and init_load == true)
		or (ok_sw and switching == true)
	local raw_faded = (ok_fo and faded_out == true)
		or (ok_fg and fading_out == true)
	Wx.raw_loading = raw_loading
	Wx.raw_faded = raw_faded
	Wx.screen_fading_in = (ok_fi and fading_in == true)
	if raw_loading or raw_faded or Wx.screen_fading_in then
		Wx.saw_loading = true
	end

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
		local ok_s, spd = Guard.ask("ENTITY::GET_ENTITY_SPEED", "h->f32", veh)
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

-- Radio dos carros vizinhos (NPCs): so o mais perto toca, baixinho e abafado, sempre
-- soando de FORA. Some em missao, dialogo, pausa, F3 aberto e com o mod desligado.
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

-- O veiculo no lugar de um carro da lista, achado pelas pessoas em volta (a mesma busca de baixo).
function Guard.vehicle_at(c: any): string?
	local me = Guard.me
	if me == nil or not vise.native.handle_valid(me) then
		return nil
	end
	local out = buffer.create(16)
	local arr = if pcall(vise.native.call, "PED::GET_PED_NEARBY_PEDS", "h,buf,i32->i32", me, out, -1) then read_u64_addr(out, 0) else 0
	local head = if arr ~= 0 then vise.memory.read(arr, 0x28) else nil
	local count = if head ~= nil then math.min(buffer.readu32(head, 0x08), 32) else 0
	local refs = if count > 0 then vise.memory.read(arr + 0x28, count * 16) else nil
	if refs == nil then
		return nil
	end
	for i = 0, count - 1 do
		local h = buffer.readstring(refs, i * 16, 16)
		local v = if h ~= me and vise.native.handle_valid(h) then VehicleHelpers.current_vehicle(h) else nil
		if v ~= nil then
			local ok, x, y = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", v, true)
			if ok and type(x) == "number" and (x - c[1]) ^ 2 + (y - c[2]) ^ 2 < 4.0 then
				return v
			end
		end
	end
	return nil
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
				if neighbor_radio_on(v) and VehicleHelpers.is_engine_running(v) and not Guard.doors(v).boat then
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

-- Qual dos carros da lista e o do jogador: o que esta no mesmo ponto do carro em que ele entrou.
-- A pe continua sendo o ultimo. O de outra pessoa parado do lado (uns 2 m) nao conta como dele.
function Guard.find_own(own_veh: string?)
	if own_veh == nil then
		return
	end
	if Guard.own_veh ~= own_veh then
		Guard.own_veh, Guard.own_key = own_veh, nil
	end
	if Guard.own_key ~= nil then
		return
	end
	local ok, x, y, z = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", own_veh, true)
	if not ok or type(x) ~= "number" then
		return
	end
	local near = 2.25
	for _, c in ipairs(Guard.cars) do
		local d2 = (c[1] - x) ^ 2 + (c[2] - y) ^ 2 + (c[3] - z) ^ 2
		if d2 < near then
			near, Guard.own_key = d2, c[19]
		end
	end
end

-- O vizinho pelo sistema do jogo: ele decide quais carros tem radio ligado, em qual estacao e o
-- quanto cada um esta aberto. Estacao original o jogo mesmo toca; a nossa vaga ele deixa muda e
-- quem toca somos nos, com os mesmos cortes e a mesma queda de volume.
local function game_neighbor(dt: number, px: number, py: number, pz: number, own_veh: string?)
	if (own_veh ~= nil and state.playing and not state.paused and not state.auto_paused) or Guard.clock - Guard.cars_at > 0.6 then
		neighbor_stop_now()
		return
	end
	local mine_x, mine_y, mine_z = px, py, pz
	if own_veh == nil and last_radio_veh ~= nil and vise.native.handle_valid(last_radio_veh) then
		local ok, x, y, z = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", last_radio_veh, true)
		if ok and type(x) == "number" then
			mine_x, mine_y, mine_z = x, y, z
		end
	end
	local best, best_d, cur, cur_d = nil, 60.0, nil, 60.0
	for _, c in ipairs(Guard.cars) do
		local own = c[19] == Guard.own_key
			or ((own_veh ~= nil or last_radio_veh ~= nil) and (c[1] - mine_x) ^ 2 + (c[2] - mine_y) ^ 2 + (c[3] - mine_z) ^ 2 < 2.25)
		local d = math.sqrt((c[1] - px) ^ 2 + (c[2] - py) ^ 2 + (c[3] - pz) ^ 2)
		local reach = Guard.car_reach(clamp(c[6], 0.0, 1.0))
		if c[5] == 1 and not own and wheel_by_hash[c[4]] ~= nil and d < reach + 3.0 and not Guard.boat_at(c) then
			if c[19] == neighbor_sent_key and d < reach + 3.0 then
				cur, cur_d = c, d
			end
			if d < best_d and d < reach then
				best, best_d = c, d
			end
		end
	end
	if cur ~= nil and best_d > cur_d - NEIGHBOR_SWITCH_MARGIN then
		best = cur
	end
	if best == nil then
		neighbor_stop_now()
		return
	end
	local c: any = best
	if c[19] ~= neighbor_sent_key and neighbor_sent_key ~= nil then
		neighbor_stop_now()
		neighbor_wait = NEIGHBOR_SWITCH_GAP
	end
	if neighbor_wait > 0 then
		return
	end
	neighbor_send_timer -= dt
	if neighbor_send_timer > 0 and neighbor_sent_key ~= nil then
		return
	end
	neighbor_send_timer = 0.1
	local open = clamp(c[6], 0.0, 1.0)
	local d, g, p, m = compute_spatial_3d(c[1], c[2], c[3], px, py, pz, 1.5, Guard.car_reach(open), 0.85, "npc_car", own_veh, 0.1)
	local gain, muffle = Guard.car_outside(open, g, m)
	-- De dentro do seu carro, com o radio desligado, ainda tem o seu vidro no meio. O teste de parede
	-- ignora o seu carro: ele batia na propria lataria e descontava duas vezes (sumia tudo).
	local glass = if own_veh ~= nil then 1.0 - state.veh_openness(own_veh) else 0.0
	emit_cmd({
		action = "neighbor_spatial", mode = 0, pan = p * 0.8, muffle = clamp(muffle + glass * 0.10, 0.0, 0.94),
		gain = gain * (1.0 - glass * 0.25), lpf = 16200, hpf = 40,
	})
	if neighbor_sent_key == nil then
		local h = Guard.heard[c[19]]
		emit_cmd({ action = "neighbor_play", key = c[19], x = c[1], y = c[2], station = if h ~= nil then h[1] else nil })
		neighbor_sent_key = c[19]
		vise.log(string.format("ViceWaves rua: carro %s a %.0f m (%.1f, %.1f), estacao 0x%08X, %d por perto", c[19], d, c[1], c[2], c[4], #Guard.cars))
	end
end

function update_neighbor_radio(dt: number, ped: string?, has_pos: boolean, px: number, py: number, pz: number, own_veh: string?)
	Guard.me = ped
	Guard.ears_t -= dt
	if Guard.ears_t <= 0.0 and has_pos and state.connected and mod_enabled then
		Guard.ears_t = 0.5
		Guard.find_own(own_veh)
		emit_cmd({ action = "car_ears", x = px, y = py, z = pz, own = Guard.own_key or "" })
	end
	local allowed = state.connected and mod_enabled and not neighbor_failed and has_pos and ped ~= nil
		and not game_paused and not grid_open and state.mission_active ~= true and not dialogue_active
	if not allowed then
		neighbor_stop_now()
		return
	end
	if neighbor_wait > 0 then
		neighbor_wait -= dt
	end
	if Guard.cars_live then
		game_neighbor(dt, px, py, pz, own_veh)
		return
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
		emit_cmd({ action = "neighbor_play", key = key, x = x, y = y })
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

-- Clima Vivo de Leonida v3: o dia tem roteiro, o ceu anda um degrau por vez (so da o proximo
-- quando o jogo confirma que o anterior acabou) e mar, vento e pocas vao junto.
Wx.PRESETS = {
	clear = { target = "am_sunny", beaufort = 1, wind = 2.0, puddle = 0.0 },
	sun_clouds = { target = "am_clouds", beaufort = 2, wind = 4.0, puddle = 0.0 },
	summer_haze = { target = "am_haze_su", beaufort = 1, wind = 3.0, puddle = 0.0 },
	overcast = { target = "am_overcast", beaufort = 3, wind = 6.5, puddle = 0.04 },
	clouds_fog = { target = "am_fog", beaufort = 1, wind = 2.5, puddle = 0.08 },
	thick_fog = { target = "am_veryfoggy", beaufort = 1, wind = 2.0, puddle = 0.12 },
	overcast_drizzle = { target = "am_drizzle", beaufort = 3, wind = 7.5, puddle = 0.34 },
	sunshower = { target = "am_shower_thick_sp", beaufort = 4, wind = 9.0, puddle = 0.48 },
	rain_wind = { target = "am_rain", beaufort = 5, wind = 12.5, puddle = 0.70 },
	heavy_rain = { target = "am_heavyrain", beaufort = 7, wind = 16.0, puddle = 0.86 },
	storm = { target = "am_thunder_storm", beaufort = 8, wind = 19.0, puddle = 0.90 },
	hail_storm = { target = "am_tropical_storm", beaufort = 10, wind = 24.0, puddle = 0.96 },
	hurricane = { target = "am_hurricane", beaufort = 12, wind = 29.0, puddle = 1.0 },
}

Wx.NATIVE_TO_PRESET = {
	am_sunny = "clear", extrasunny = "clear", clear = "clear", sunny = "clear",
	am_clouds = "sun_clouds", clouds = "sun_clouds",
	am_haze_su = "summer_haze",
	am_overcast = "overcast", overcast = "overcast", wind = "overcast",
	am_fog = "clouds_fog", foggy = "clouds_fog", smog = "clouds_fog",
	am_veryfoggy = "thick_fog",
	am_drizzle = "overcast_drizzle", drizzle = "overcast_drizzle",
	am_shower_thick_sp = "sunshower", clearing = "sunshower",
	am_rain = "rain_wind", rain = "rain_wind",
	am_heavyrain = "heavy_rain",
	am_thunder_storm = "storm", thunder = "storm",
	am_tropical_storm = "hail_storm", hail = "hail_storm",
	am_hurricane = "hurricane", hurricane = "hurricane",
}

Wx.PRESET_ORDER = {
	"auto", "clear", "sun_clouds", "summer_haze", "overcast", "clouds_fog", "thick_fog",
	"overcast_drizzle", "sunshower", "rain_wind", "heavy_rain", "storm", "hail_storm", "hurricane",
}

Wx.TIME_SLOTS = {
	{ h = 6, m = 0, label = "06:00 — Amanhecer" },
	{ h = 10, m = 0, label = "10:00 — Manha" },
	{ h = 14, m = 0, label = "14:00 — Tarde" },
	{ h = 17, m = 30, label = "17:30 — Por do Sol" },
	{ h = 20, m = 30, label = "20:30 — Noite" },
	{ h = 23, m = 30, label = "23:30 — Madrugada" },
	{ h = 2, m = 30, label = "02:30 — Balada" },
}

Wx.HUD_META = {
	auto = { "CLIMA AUTO", 0.44, 0.86, 0.78 },
	clear = { "ENSOLARADO", 0.94, 0.78, 0.36 },
	night = { "NOITE", 0.72, 0.80, 0.92 },
	sun_clouds = { "NUBLADO", 0.88, 0.86, 0.70 },
	summer_haze = { "NEBLINA VERAO", 0.92, 0.80, 0.46 },
	overcast = { "ENCOBERTO", 0.64, 0.70, 0.78 },
	clouds_fog = { "NEVOEIRO", 0.74, 0.80, 0.86 },
	thick_fog = { "NEVOEIRO DENSO", 0.68, 0.76, 0.84 },
	overcast_drizzle = { "GAROA", 0.48, 0.78, 0.92 },
	sunshower = { "CHUVA FRACA", 0.44, 0.76, 0.95 },
	rain_wind = { "CHUVA", 0.36, 0.72, 0.96 },
	heavy_rain = { "CHUVA FORTE", 0.30, 0.64, 0.96 },
	storm = { "CHUVA E TROVOES", 0.64, 0.62, 0.96 },
	hail_storm = { "TEMPESTADE", 0.72, 0.56, 0.98 },
	hurricane = { "FURACAO", 0.92, 0.44, 0.50 },
	clouds = { "NUBLADO", 0.78, 0.82, 0.88 },
	foggy = { "NEVOEIRO", 0.74, 0.80, 0.86 },
	drizzle = { "GAROA", 0.48, 0.78, 0.92 },
	rain = { "CHUVA", 0.36, 0.72, 0.96 },
	thunder = { "TEMPESTADE", 0.68, 0.62, 0.94 },
}

function Wx.ensure_hashes()
	if Wx.HASH_TO_KIND ~= nil or type(vise.joaat) ~= "function" then
		return
	end
	Wx.HASH_TO_KIND = {}
	for name, kind in pairs({
		am_sunny = "clear", extrasunny = "clear", clear = "clear", sunny = "clear", am_clouds = "clouds", clouds = "clouds", am_haze_su = "summer_haze", am_overcast = "overcast", overcast = "overcast", am_fog = "foggy", foggy = "foggy", smog = "foggy", am_veryfoggy = "thick_fog", am_drizzle = "drizzle", drizzle = "drizzle", am_shower_thick_sp = "sunshower", clearing = "clouds", am_rain = "rain", rain = "rain", am_heavyrain = "heavy_rain", am_thunder_storm = "storm", thunder = "thunder", am_tropical_storm = "hail_storm", am_hurricane = "hurricane", hurricane = "hurricane",
	}) do
		Wx.HASH_TO_KIND[vise.joaat(name)] = kind
	end
	Wx.HASH_TO_NATIVE = {}
	for name in pairs(Wx.NATIVE_TO_PRESET) do
		Wx.HASH_TO_NATIVE[vise.joaat(name)] = name
	end
end

function Wx.poll_hud(dt: number)
	-- Fade dinamico igual ao HUD do GTA VI: so aparece por alguns segundos e some sozinho!
	if not grid_open and not game_paused and (vise.input.just_pressed("Z") or vise.input.just_pressed("Down")) then
		Wx.hud_hold = math.max(Wx.hud_hold, 7.0)
	end
	Wx.hud_hold = math.max(0.0, Wx.hud_hold - dt)
	Wx.ask_t = math.max(0.0, Wx.ask_t - dt)
	if Wx.hud_hold > 0.0 and Wx.hud_cam_ok and (not dialogue_active or Wx.pending_id ~= "" or Wx.ask_t > 0.0) and not game_paused and not loading_screen_active then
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
	local ok_gc, gc_on = Guard.ask("CAMERA::IS_GAMEPLAY_CAM_RENDERING", "->b")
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
	if a <= 0.01 or not Wx.hud_enabled or not mod_enabled or grid_open or game_paused or loading_screen_active or not Wx.hud_cam_ok or (dialogue_active and Wx.pending_id == "" and Wx.ask_t <= 0.0) then
		return
	end
	local is_night = Wx.hud_hour >= 19 or Wx.hud_hour <= 5
	local choosing = Wx.pending_id ~= ""
	local raw_kind = if choosing then Wx.pending_id else Wx.hud_kind
	local vis_kind = if raw_kind == "clear" and is_night then "night" else raw_kind
	local meta = Wx.HUD_META[vis_kind] or Wx.HUD_META.clear
	local label, ar, ag, ab = meta[1], meta[2], meta[3], meta[4]

	-- Ceu fechando para chover: o jogador fica sabendo antes da primeira gota.
	if not choosing and Wx.active and Wx.WET[Wx.goal] and not Wx.WET[Wx.cur_preset] then
		label = if Wx.goal == "hurricane" then "FURACAO CHEGANDO" else "CHUVA CHEGANDO"
	end
	local txt = if choosing then ("> " .. label) else label
	if Wx.ask_t > 0.0 and state.mission_active == true then
		txt = "O CLIMA DA MISSAO VAI MUDAR. TEM CERTEZA? [F6] = SIM"
	end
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

	-- Barra discreta de confirmacao (2 s) enquanto o usuario clica F6 varias vezes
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

function Wx.release_native(sky_too: boolean)
	if sky_too then
		pcall(vise.native.call, "MISC::CLEAR_OVERRIDE_WEATHER", "->")
		pcall(vise.native.call, "MISC::CLEAR_WEATHER_TYPE_PERSIST", "->")
		pcall(vise.native.call, "MISC::_SET_WEATHER_TYPE_FROZEN", "b->", false)
	end
	Wx.set_ocean(nil)
	pcall(vise.native.call, "MISC::_CLEAR_PUDDLE_LEVEL_OVERRIDE", "->")
	pcall(vise.native.call, "MISC::SET_WIND_SPEED", "f32->", -1.0)
	Wx.last_beaufort_i = -1
	Wx.sent_wind = -1.0
	Wx.sent_puddle = -1.0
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
-- ZERO chamadas nativas de clima/oceano ate parar de clicar por 2 s!
function Wx.cycle_manual()
	if not vise.native.available() or not mod_enabled or game_paused or loading_screen_active then
		return
	end
	local mission = state.mission_active == true
	if mission and not Wx.mission_ok then
		-- O clima e da missao: o primeiro F6 pergunta, o segundo confirma. Sem resposta, nada muda.
		Wx.hud_hold = math.max(Wx.hud_hold, 7.0)
		if Wx.ask_t <= 0.0 then
			Wx.ask_t = 7.0
			return
		end
		Wx.mission_ok = true
		Wx.ask_t = 0.0
	end
	Wx.login_applied = true
	if Wx.pending_id == "" then
		-- O primeiro toque so MOSTRA a escolha atual: esbarrar no F6 nao muda o clima.
		Wx.pending_id = if Wx.manual_preset ~= "" then Wx.manual_preset else "auto"
		Wx.manual_idx = Wx.find_order_idx(Wx.pending_id)
		Wx.pending_timer = if mission then 5.0 else Wx.SELECT_COMMIT_SECS
		Wx.hud_hold = math.max(Wx.hud_hold, 6.0)
		return
	end
	Wx.manual_idx = (Wx.manual_idx % #Wx.PRESET_ORDER) + 1
	Wx.pending_id = Wx.PRESET_ORDER[Wx.manual_idx]
	Wx.pending_timer = Wx.SELECT_COMMIT_SECS
	Wx.hud_hold = math.max(Wx.hud_hold, 8.0)
end

function Wx.cycle_time()
	if not vise.native.available() or not mod_enabled or game_paused or loading_screen_active then return end
	Wx.login_applied = true
	Wx.login_lock_secs = 0.0
	Wx.time_idx = ((Wx.time_idx or 0) % #Wx.TIME_SLOTS) + 1
	local s = Wx.TIME_SLOTS[Wx.time_idx]
	if pcall(vise.native.call, "CLOCK::SET_CLOCK_TIME", "i32,i32,i32,b->", s.h, s.m, 0, false) then
		Wx.hud_hour, Wx.hud_min, Wx.last_clock_mins = s.h, s.m, s.h * 60 + s.m
		Wx.hud_hold = math.max(Wx.hud_hold, 8.0)
		emit_cmd({ action = "show_toast", title = "Hora do Dia [Shift+F6]", subtitle = s.label, accent = if s.h >= 19 or s.h <= 5 then "#818cf8" else "#f59e0b" })
	end
end

function Wx.seed_rng()
	local n = (tonumber(vise.storage.get("login_rng_nonce")) or 0) + 1
	vise.storage.set("login_rng_nonce", n)
	local raw = n * 2654435761 + (Wx.hud_hour * 60 + Wx.hud_min) * 97
	if type(last_game_timer) == "number" then raw += math.floor(last_game_timer) * 31 end
	local ok_g, gt = pcall(vise.native.call, "MISC::GET_GAME_TIMER", "->i32")
	if ok_g and type(gt) == "number" then raw += gt * 17 end
	local ok_c, cs = pcall(vise.native.call, "CLOCK::GET_CLOCK_SECONDS", "->i32")
	if ok_c and type(cs) == "number" then raw += cs * 1013 end
	if type(state.elapsed) == "number" then raw += math.floor(state.elapsed * 1000) * 13 end
	local sd = math.floor(math.abs(raw)) % 2147483647
	pcall(math.randomseed, if sd == 0 then 1 else sd)
	math.random(); math.random(); math.random()
end

function Wx.pick_login_time(): (number, number, string)
	local last_b = tostring(vise.storage.get("last_login_band") or "")
	local bs = { { "dawn", 18 }, { "afternoon", 24 }, { "night", 36 }, { "latenight", 22 } }
	local b = Wx.pick_weighted(bs)
	for _ = 1, 5 do if b ~= last_b then break end b = Wx.pick_weighted(bs) end
	local h = if b == "dawn" then math.random(6, 8) elseif b == "afternoon" then math.random(15, 18) elseif b == "night" then math.random(19, 23) else math.random(0, 3)
	return h, math.random(0, 11) * 5, b
end

function Wx.pick_login_wx(): string
	local last_w = tostring(vise.storage.get("last_login_wx") or "")
	local os_w = {
		{ "clear", 8 }, { "sun_clouds", 11 }, { "summer_haze", 4 }, { "overcast", 9 },
		{ "clouds_fog", 6 }, { "thick_fog", 3 }, { "overcast_drizzle", 8 }, { "sunshower", 8 },
		{ "rain_wind", 12 }, { "heavy_rain", 10 }, { "storm", 11 }, { "hail_storm", 9 }, { "hurricane", 1 },
	}
	local w = Wx.pick_weighted(os_w)
	for _ = 1, 5 do if w ~= last_w then break end w = Wx.pick_weighted(os_w) end
	return w
end

function Wx.apply_varied_login(change_clock: boolean, instant: boolean)
	Wx.seed_rng()
	local w = Wx.pick_login_wx()
	local h, m, b = Wx.hud_hour, Wx.hud_min, "keep"
	if change_clock then
		h, m, b = Wx.pick_login_time()
		if pcall(vise.native.call, "CLOCK::SET_CLOCK_TIME", "i32,i32,i32,b->", h, m, 0, false) then
			Wx.hud_hour, Wx.hud_min, Wx.last_clock_mins = h, m, h * 60 + m
			Wx.login_target_h, Wx.login_target_m, Wx.login_lock_secs = h, m, 1.5
		end
		vise.storage.set("last_login_band", b)
	end
	Wx.goal = w
	Wx.go(w, if instant then 0.25 else 15.0)
	Wx.hud_kind, Wx.hud_last_kind = w, w
	Wx.hud_hold = math.max(Wx.hud_hold, 10.0)
	vise.storage.set("last_login_wx", w)
	vise.log(string.format("ViceWaves clima: entrada variada -> %s (%02d:%02d, %s, clock=%s)", w, h, m, b, tostring(change_clock)))
	if state.connected then
		local meta = Wx.HUD_META[w]
		emit_cmd({ action = "show_toast", title = "Entrada Variada de Leonida", subtitle = string.format("%s — %02d:%02d", if meta ~= nil then meta[1] else w, h, m), accent = "#38bdf8" })
	end
end

function Wx.commit_manual()
	local chosen = Wx.pending_id
	Wx.pending_id = ""
	Wx.pending_timer = 0.0
	if chosen == "" or chosen == (if Wx.manual_preset ~= "" then Wx.manual_preset else "auto") then
		return -- nada mudou
	end
	if chosen == "auto" then
		Wx.manual_preset = ""
		Wx.goal = Wx.cur_preset -- senao o aviso "CHUVA CHEGANDO" da escolha antiga continuava na tela
		Wx.hold = 60.0
		Wx.hud_hold = math.max(Wx.hud_hold, 8.0)
		vise.log("ViceWaves clima [F6]: AUTO (ciclo vivo)")
	else
		Wx.manual_preset = chosen
		if state.mission_active == true then
			Wx.mission_saved_preset = "" -- vale a escolha nova, nao a de antes da missao
		end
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

-- O ceu de verdade, lido do jogo: o que sai, o que entra e em que ponto da mistura esta.
-- E isto (e nao um cronometro nosso) que diz quando a transicao acabou: camera lenta e queda de
-- quadros atrasam o relogio do jogo, e pedir outro clima antes da hora fazia o ceu saltar.
function Wx.read_sky(): (number, number, number)
	if Wx.buf == nil then
		Wx.buf = { buffer.create(8), buffer.create(8), buffer.create(8) }
	end
	local b = Wx.buf
	local ok = pcall(vise.native.call, "MISC::GET_CURR_WEATHER_STATE", "buf,buf,buf->", b[1], b[2], b[3])
	if not ok then
		local ok_p, p = pcall(vise.native.call, "MISC::GET_PREV_WEATHER_TYPE_HASH_NAME", "->u32")
		local h = if ok_p and type(p) == "number" then p else 0
		return h, h, 0.0
	end
	local k = buffer.readf32(b[3], 0)
	return buffer.readu32(b[1], 0), buffer.readu32(b[2], 0), if k == k then clamp(k, 0.0, 1.0) else 0.0
end

-- Clima que domina o ceu agora e se ele esta sozinho (sem mistura pela metade).
function Wx.live(): (string?, boolean, number)
	Wx.ensure_hashes()
	local p, n, k = Wx.read_sky()
	local h = if k >= 0.5 then n else p
	local name = if Wx.HASH_TO_NATIVE ~= nil then Wx.HASH_TO_NATIVE[h] else nil
	return Wx.NATIVE_TO_PRESET[name or ""], p == n or k <= 0.02 or k >= 0.98, h
end

-- Comeca UM degrau do ceu. So e chamada com o ceu parado (ou com a tela preta).
function Wx.go(preset_id: string, secs: number)
	local dst = Wx.PRESETS[preset_id]
	if dst == nil then
		return
	end
	if not Wx.active then
		local live = Wx.live()
		-- Mar, vento e pocas partem do que ja esta no mundo, nao de um mar calmo inventado.
		local ok_r, r = pcall(vise.native.call, "MISC::_GET_RAIN_PUDDLE_LEVEL", "->f32")
		Wx.cur_puddle = if ok_r and type(r) == "number" and r == r then clamp(r, 0.0, 1.0) else 0.0
		local base = Wx.PRESETS[live or "clear"]
		Wx.cur_beaufort = base.beaufort
		Wx.cur_wind = base.wind
		Wx.last_beaufort_i = -1
		Wx.active = true
	end
	Wx.step = {
		from = Wx.cur_preset,
		hash = vise.joaat(dst.target),
		dur = math.max(1.0, secs),
		t = 0.0,
		probe = 0.0,
		k = nil,
		pair = 0,
		jump = 0.0,
	}
	Wx.cur_preset = preset_id
	Wx.from_beaufort = Wx.cur_beaufort
	Wx.from_wind = Wx.cur_wind
	Wx.apply_native_transition(dst.target, Wx.step.dur)
end

-- Acompanha o degrau atual e cuida de mar, vento e pocas.
function Wx.follow(dt: number)
	local dst = Wx.PRESETS[Wx.cur_preset]
	local s = Wx.step
	if s ~= nil then
		s.t += dt
		local mu = Wx.smoothstep(s.t / s.dur)
		Wx.cur_beaufort = Wx.from_beaufort + (dst.beaufort - Wx.from_beaufort) * mu
		Wx.cur_wind = Wx.from_wind + (dst.wind - Wx.from_wind) * mu
		s.probe -= dt
		if s.probe <= 0.0 then
			s.probe = 0.25
			local p, n, k = Wx.read_sky()
			-- Mede o maior degrau da mistura: se o ceu saltar, fica escrito no registro.
			if s.k ~= nil and s.pair == p + n then
				s.jump = math.max(s.jump, math.abs(k - s.k))
			end
			s.k = k
			s.pair = p + n
			local arrived = (p == s.hash and (n == s.hash or k <= 0.02)) or (n == s.hash and k >= 0.98)
			if s.t >= s.dur * 0.9 and (arrived or s.t >= s.dur + 45.0) then
				vise.log(string.format(
					"ViceWaves ceu: %s -> %s em %.0fs (pedido %.0fs), maior degrau %.3f%s",
					s.from, Wx.cur_preset, s.t, s.dur, s.jump,
					if arrived then "" else ", SEM confirmacao do jogo"
				))
				Wx.step = nil
				Wx.rest = 0.0
			end
		end
	else
		Wx.rest += dt
		Wx.cur_beaufort = dst.beaufort
		Wx.cur_wind = dst.wind
	end

	-- Poca so cresce com chuva caindo de verdade, e seca bem mais devagar do que enche.
	if dst.puddle > Wx.cur_puddle and Wx.rain > 0.05 then
		Wx.cur_puddle = math.min(dst.puddle, Wx.cur_puddle + dt / 90.0)
	elseif dst.puddle < Wx.cur_puddle then
		Wx.cur_puddle = math.max(dst.puddle, Wx.cur_puddle - dt / 240.0)
	end

	-- O mar muda de grau em grau e nunca dois seguidos: a onda cresce, nao pula.
	Wx.sea_cd -= dt
	local bi = math.floor(clamp(Wx.cur_beaufort + 0.5, 0.0, 12.0))
	if bi ~= Wx.last_beaufort_i and Wx.sea_cd <= 0.0 then
		if Wx.last_beaufort_i >= 0 then
			bi = Wx.last_beaufort_i + (if bi > Wx.last_beaufort_i then 1 else -1)
		end
		Wx.last_beaufort_i = bi
		Wx.sea_cd = 6.0
		Wx.set_ocean(bi)
	end

	Wx.apply_cd -= dt
	if Wx.apply_cd <= 0.0 then
		Wx.apply_cd = 0.25
		if math.abs(Wx.cur_wind - Wx.sent_wind) > 0.02 then
			Wx.sent_wind = Wx.cur_wind
			pcall(vise.native.call, "MISC::SET_WIND_SPEED", "f32->", Wx.cur_wind)
		end
		if math.abs(Wx.cur_puddle - Wx.sent_puddle) > 0.002 then
			Wx.sent_puddle = Wx.cur_puddle
			pcall(vise.native.call, "MISC::_SET_PUDDLE_LEVEL_OVERRIDE", "f32->", Wx.cur_puddle)
		end
	end
end

-- Escada do ceu: so se anda um degrau por vez, para cima e para baixo.
Wx.CHAIN = { "clear", "sun_clouds", "overcast", "overcast_drizzle", "rain_wind", "heavy_rain", "storm", "hail_storm", "hurricane" }
Wx.RANK = {}
for i, id in ipairs(Wx.CHAIN) do
	Wx.RANK[id] = i
end
Wx.WET = { sunshower = true, overcast_drizzle = true, rain_wind = true, heavy_rain = true, storm = true, hail_storm = true, hurricane = true }

function Wx.next_step(cur: string, goal: string): string
	if cur == goal then
		return goal
	end
	local r, g = Wx.RANK[cur], Wx.RANK[goal]
	if cur == "clouds_fog" or cur == "thick_fog" then
		return if g ~= nil and g >= 3 then "overcast" else "sun_clouds"
	elseif cur == "summer_haze" then
		return if g ~= nil and g >= 3 then "overcast" else "sun_clouds"
	elseif cur == "sunshower" then
		return if g ~= nil and g >= 3 then "overcast_drizzle" else "sun_clouds"
	elseif goal == "clouds_fog" or goal == "thick_fog" then
		return if r <= 3 then goal else Wx.CHAIN[r - 1]
	elseif goal == "summer_haze" then
		return if r <= 3 then goal else Wx.CHAIN[r - 1]
	elseif goal == "sunshower" then
		return if r == 1 then "sun_clouds" elseif r <= 4 then "sunshower" else Wx.CHAIN[r - 1]
	end
	return Wx.CHAIN[if g > r then r + 1 else r - 1]
end

-- O dia tem historia. Cada um vai das 5h as 5h (uma noite de chuva atravessa a meia-noite) e o
-- mod lembra dos anteriores: nunca dois iguais seguidos, neblina nunca vira novela, chuva sempre volta.
Wx.DAYS = {
	praia = { w = 20, { 5, "sun_clouds" }, { 8, "clear" }, { 16, "sun_clouds" }, { 19, "clear" } },
	nuvens = { w = 16, { 5, "clear" }, { 9, "sun_clouds" }, { 13, "overcast" }, { 15.5, "sun_clouds" }, { 20, "clear" } },
	mormaco = {
		w = 20, wet = true,
		{ 5, "clear" }, { 10, "sun_clouds" }, { 13.5, "overcast" }, { 14.5, "rain_wind" }, { 15.3, "storm" },
		{ 17, "rain_wind" }, { 17.6, "sunshower" }, { 18.6, "sun_clouds" }, { 20.5, "clear" },
	},
	passageira = {
		w = 14, wet = true,
		{ 5, "sun_clouds" }, { 8.5, "clear" }, { 11.5, "sun_clouds" }, { 12.5, "sunshower" }, { 13.5, "clear" },
		{ 16, "overcast" }, { 17, "overcast_drizzle" }, { 18.2, "sun_clouds" }, { 20, "clear" },
	},
	noite_de_chuva = {
		w = 18, wet = true,
		{ 5, "clear" }, { 11, "sun_clouds" }, { 18.5, "overcast" }, { 20, "overcast_drizzle" }, { 21, "rain_wind" },
		{ 24.5, "overcast_drizzle" }, { 26, "overcast" }, { 27.5, "sun_clouds" },
	},
	cinza = {
		w = 8, wet = true,
		{ 5, "overcast" }, { 8, "overcast_drizzle" }, { 11, "overcast" }, { 14, "sunshower" }, { 15, "sun_clouds" },
		{ 21, "clear" },
	},
	manha_de_neblina = {
		w = 10, fog = true,
		{ 5, "clouds_fog" }, { 8, "sun_clouds" }, { 10.5, "clear" }, { 18, "sun_clouds" }, { 22, "clear" },
	},
	noite_de_neblina = {
		w = 6, fog = true,
		{ 5, "clear" }, { 14, "sun_clouds" }, { 23, "clouds_fog" }, { 26, "sun_clouds" },
	},
	furacao = {
		w = 2, wet = true,
		{ 5, "clear" }, { 9, "sun_clouds" }, { 12, "overcast" }, { 13.5, "rain_wind" }, { 15, "storm" },
		{ 16.5, "hurricane" }, { 18.5, "storm" }, { 20, "rain_wind" }, { 21.5, "overcast" }, { 24, "sun_clouds" },
	},
}
Wx.DAY_IDS = {
	"praia", "nuvens", "mormaco", "passageira", "noite_de_chuva", "cinza", "manha_de_neblina", "noite_de_neblina", "furacao",
}
Wx.HURRICANE_GAP = 14 -- dias do jogo, no minimo, entre dois furacoes
Wx.MAX_DRY = 4500.0 -- 75 min jogando sem uma gota: chama uma chuva
Wx.MAX_WET = 3000.0 -- 50 min de chuva direto: o ceu abre
Wx.MAX_FOG = 1500.0 -- 25 min de neblina: dissipa

function Wx.day_hour(): number
	return 5.0 + ((Wx.hud_hour + Wx.hud_min / 60.0) - 5.0) % 24.0
end

function Wx.save_diary()
	local d = Wx.diary
	pcall(vise.storage.set, "wx_diary", string.format(
		"%s|%.2f|%s|%s|%d|%d|%d", d.kind, d.shift, d.last, d.last2, d.dry_days, d.calm_days, math.floor(d.dry)
	))
end

function Wx.pick_day()
	local d = Wx.diary
	local opts = {}
	for _, id in ipairs(Wx.DAY_IDS) do
		local day = Wx.DAYS[id]
		local w = day.w
		if day.wet then
			w *= if d.dry_days >= 2 then 4.0 elseif d.dry_days == 1 then 1.4 else 0.6
		end
		local yesterday, before = Wx.DAYS[d.kind], Wx.DAYS[d.last]
		local fog_near = (yesterday ~= nil and yesterday.fog) or (before ~= nil and before.fog)
		if id == d.kind or (day.fog and fog_near) or (id == "furacao" and d.calm_days < Wx.HURRICANE_GAP) then
			w = 0.0
		end
		if w > 0.0 then
			table.insert(opts, { id, w })
		end
	end
	local id = Wx.pick_weighted(opts)
	d.last2 = d.last
	d.last = d.kind
	d.kind = id
	d.shift = Wx.rnd(-0.7, 0.9)
	d.dry_days = if Wx.DAYS[id].wet then 0 else d.dry_days + 1
	d.calm_days = if id == "furacao" then 0 else math.min(99, d.calm_days + 1)
	Wx.save_diary()
	vise.log("ViceWaves clima: dia novo = " .. id)
end

function Wx.open_diary()
	Wx.diary = { kind = "", shift = 0.0, last = "", last2 = "", dry_days = 1, calm_days = 5, dry = 0.0 }
	local ok, raw = pcall(vise.storage.get, "wx_diary")
	local p = if ok and type(raw) == "string" then string.split(raw, "|") else {}
	if #p == 7 and Wx.DAYS[p[1]] ~= nil then
		Wx.diary = {
			kind = p[1],
			shift = clamp(tonumber(p[2]) or 0.0, -1.0, 1.0),
			last = p[3],
			last2 = p[4],
			dry_days = tonumber(p[5]) or 0,
			calm_days = tonumber(p[6]) or 0,
			dry = tonumber(p[7]) or 0.0,
		}
		vise.log("ViceWaves clima: continua o dia = " .. p[1])
	else
		Wx.pick_day()
	end
end

-- O que o roteiro de hoje pede nesta hora (`ahead` = horas adiante).
function Wx.script_goal(ahead: number): string
	local day = Wx.DAYS[Wx.diary.kind]
	local h = Wx.day_hour() + ahead
	local goal = day[1][2]
	for i = 2, #day do
		if h >= day[i][1] + Wx.diary.shift then
			goal = day[i][2]
		end
	end
	return goal
end

-- A musica chama a chuva. Musica que fala de chuva tem boa chance; a radio Chuva e Madrugada tem
-- alguma; musica de madrugada, pouca. Nao e sempre: se fosse, deixava de ser magico.
function Wx.is_rain_song(txt: string): boolean
	local s = string.lower(txt)
	if string.find(s, "%f[%a]rain%f[%A]") or string.find(s, "%f[%a]rain[sy]%f[%A]") or string.find(s, "%f[%a]raining%f[%A]") then
		return true
	end
	for _, w in ipairs({ "%f[%a]chuva", "%f[%a]chov", "%f[%a]lluvia", "%f[%a]tempestade", "%f[%a]thunderstorm", "%f[%a]storm%f[%A]" }) do
		if string.find(s, w) then
			return true
		end
	end
	return false
end

Wx.LOUD = { "baile", "balada", "nitro", "subzero", "rewind", "foco", "talk" }

function Wx.listen(dt: number)
	Wx.song_cd = math.max(0.0, Wx.song_cd - dt)
	local on = state.playing and not state.paused and not state.auto_paused and not state.is_vinheta
		and state.active_station ~= nil and state.track_title ~= "" and active_club_station == nil
	if not on then
		return
	end
	local station = tostring(state.active_station)
	local key = station .. "|" .. state.track_title
	if key ~= Wx.song then
		Wx.song = key
		Wx.song_t = 0.0
	end
	local before = Wx.song_t
	Wx.song_t += dt
	-- Espera 12 s de musica: quem esta so passando pelas estacoes nao muda o tempo.
	if before >= 12.0 or Wx.song_t < 12.0 then
		return
	end
	if Wx.song_cd > 0.0 or Wx.spell ~= nil or Wx.manual_preset ~= "" or Wx.dry_now < 480.0 or Wx.WET[Wx.goal] then
		return
	end
	local night = Wx.hud_hour >= 19 or Wx.hud_hour <= 4
	local low = string.lower(station)
	local chance = 0.0
	local strong = false
	if Wx.is_rain_song(state.track_title .. " " .. state.track_artist) then
		chance = if night then 0.8 else 0.55
		strong = true
	elseif string.find(low, "chuva", 1, true) then
		chance = if night then 0.35 else 0.15
		strong = night
	elseif Wx.hud_hour <= 4 then
		chance = 0.08
		for _, w in ipairs(Wx.LOUD) do
			if string.find(low, w, 1, true) then
				chance = 0.0
			end
		end
	end
	if chance > 0.0 and math.random() < chance then
		Wx.song_cd = 1500.0
		Wx.spell = { goal = if strong then "rain_wind" else "overcast_drizzle", left = 270.0, quick = true }
		vise.log("ViceWaves clima: a musica chamou a chuva")
	end
end

-- Limites de seguranca: nem deserto, nem diluvio, nem neblina sem fim.
function Wx.balance(dt: number)
	local wet = Wx.WET[Wx.cur_preset] == true
	if wet then
		Wx.wet_run += dt
		Wx.dry_now = 0.0
		Wx.diary.dry = 0.0
	else
		Wx.wet_run = 0.0
		Wx.dry_now += dt
		Wx.diary.dry += dt
	end
	Wx.fog_run = if Wx.cur_preset == "clouds_fog" or Wx.cur_preset == "thick_fog" then Wx.fog_run + dt else 0.0
	Wx.save_cd -= dt
	if Wx.save_cd <= 0.0 then
		Wx.save_cd = 300.0
		Wx.save_diary()
	end
	if Wx.manual_preset ~= "" then
		return -- clima escolhido no F6: nada de pedir chuva ou sol por conta propria
	end
	if Wx.spell ~= nil then
		-- O tempo so corre depois de o ceu chegar la.
		if Wx.cur_preset == Wx.spell.goal and Wx.step == nil then
			Wx.spell.left -= dt
			if Wx.spell.left <= 0.0 then
				Wx.spell = nil
			end
		end
		return
	end
	if Wx.wet_run >= Wx.MAX_WET or Wx.fog_run >= Wx.MAX_FOG then
		Wx.spell = { goal = "sun_clouds", left = 720.0, quick = false }
		vise.log("ViceWaves clima: chega, o ceu vai abrir")
	elseif Wx.diary.dry >= Wx.MAX_DRY and not Wx.WET[Wx.script_goal(0.0)] and not Wx.WET[Wx.script_goal(2.0)] then
		Wx.spell = { goal = if math.random() < 0.6 then "rain_wind" else "overcast_drizzle", left = Wx.rnd(360.0, 600.0), quick = false }
		vise.log("ViceWaves clima: faz tempo que nao chove, vem chuva")
	end
end

-- Outro script (uma missao, por exemplo) ja trocou o clima? Entao ele nao e mais nosso.
function Wx.sky_is_ours(): boolean
	Wx.ensure_hashes()
	if Wx.buf2 == nil then
		Wx.buf2 = { buffer.create(8), buffer.create(8) }
	end
	local ok = pcall(vise.native.call, "MISC::_GET_WEATHER_OVERRIDE", "buf,buf->", Wx.buf2[1], Wx.buf2[2])
	if not ok or Wx.HASH_TO_NATIVE == nil then
		return true
	end
	local mine = vise.joaat(Wx.PRESETS[Wx.cur_preset].target)
	local from = if Wx.step ~= nil and Wx.PRESETS[Wx.step.from] ~= nil then vise.joaat(Wx.PRESETS[Wx.step.from].target) else mine
	for i = 1, 2 do
		local h = buffer.readu32(Wx.buf2[i], 0)
		if h ~= mine and h ~= from and Wx.HASH_TO_NATIVE[h] ~= nil then
			return false
		end
	end
	return true
end

-- Devolve clima, mar, vento e pocas ao ciclo do proprio jogo (missao, mod desligado, descarregar).
function Wx.finish(reason: string)
	Wx.pending_id = ""
	Wx.pending_timer = 0.0
	Wx.manual_preset = ""
	Wx.spell = nil
	if not Wx.active then
		return
	end
	-- Se a missao ja pos o clima dela, limpar aqui apagaria o clima DA MISSAO.
	Wx.release_native(Wx.sky_is_ours())
	Wx.step = nil
	Wx.active = false
	Wx.cur_preset = "clear"
	vise.log("ViceWaves clima: devolvido ao jogo (" .. reason .. ")")
end

-- Missao com o clima trocado pelo jogador: so a escolha dele; o roteiro do dia continua parado.
function Wx.mission_tick(dt: number)
	Wx.login_applied, Wx.login_lock_secs = true, 0.0
	Wx.last_clock_mins = -1
	if game_paused or loading_screen_active then
		return
	end
	if Wx.pending_id ~= "" then
		Wx.pending_timer -= dt
		if Wx.pending_timer <= 0.0 then
			Wx.commit_manual()
		end
	end
	if Wx.manual_preset == "" then
		if Wx.pending_id == "" then
			Wx.mission_ok = false
			Wx.finish("missao")
		end
		return
	end
	Wx.goal = Wx.manual_preset
	if Wx.active then
		Wx.follow(dt)
	end
	if Wx.step ~= nil or Wx.pending_id ~= "" or (Wx.active and Wx.cur_preset == Wx.goal) then
		return
	end
	if not Wx.active then
		local live, alone = Wx.live()
		Wx.take_wait += dt
		if not alone and Wx.take_wait < 4.0 then
			return
		end
		Wx.take_wait = 0.0
		Wx.cur_preset = live or "sun_clouds"
	end
	Wx.go(Wx.goal, Wx.STEP_MANUAL)
end

function Wx.tick(dt: number)
	if not vise.native.available() then
		return
	end
	Wx.poll_hud(dt)
	-- Antes da saida da missao: o radio usa esta chuva, e ela ficava congelada no valor antigo.
	Wx.rain_cd -= dt
	if Wx.rain_cd <= 0.0 then
		Wx.rain_cd = 1.0
		local ok_r, r = pcall(vise.native.call, "MISC::GET_RAIN_LEVEL", "->f32")
		Wx.rain = if ok_r and type(r) == "number" and r == r then r else 0.0
	end
	if mod_enabled and state.mission_active == true and Wx.mission_ok then
		Wx.mission_tick(dt)
		return
	end
	Wx.mission_ok = false
	if not mod_enabled or state.mission_active == true then
		Wx.login_applied, Wx.login_lock_secs = true, 0.0
		if state.mission_active == true and Wx.manual_preset ~= "" and Wx.mission_saved_preset == "" then
			Wx.mission_saved_preset = Wx.manual_preset
			Wx.mission_restore_cd = 3.0
		end
		Wx.finish(if mod_enabled then "missao" else "mod desligado")
		Wx.last_clock_mins = -1
		Wx.hold = 40.0
		return
	end
	if not Wx.login_applied and not Wx.raw_loading then
		Wx.login_applied = true
		if Wx.boost and Wx.varied_login and Wx.manual_preset == "" and Wx.pending_id == "" then
			if Wx.raw_faded or Wx.screen_fading_in then
				Wx.apply_varied_login(true, true)
			elseif Wx.saw_loading then
				Wx.apply_varied_login(false, false)
			end
		end
	end
	if Wx.login_lock_secs > 0.0 then
		Wx.login_lock_secs -= dt
		if (Wx.raw_faded or Wx.screen_fading_in) and Wx.login_target_h >= 0 and Wx.hud_hour ~= Wx.login_target_h then
			if pcall(vise.native.call, "CLOCK::SET_CLOCK_TIME", "i32,i32,i32,b->", Wx.login_target_h, Wx.login_target_m, 0, false) then
				Wx.hud_hour, Wx.hud_min, Wx.last_clock_mins = Wx.login_target_h, Wx.login_target_m, Wx.login_target_h * 60 + Wx.login_target_m
			end
		end
		if not Wx.raw_faded and not Wx.screen_fading_in then Wx.login_lock_secs = 0.0 end
	end
	if game_paused or loading_screen_active then
		return
	end
	if Wx.mission_saved_preset ~= "" then
		Wx.mission_restore_cd -= dt
		if Wx.mission_restore_cd <= 0.0 then
			local r = Wx.mission_saved_preset
			Wx.mission_saved_preset, Wx.manual_preset, Wx.goal = "", r, r
			Wx.go(r, Wx.STEP_MANUAL)
			Wx.hud_kind, Wx.hud_last_kind, Wx.hud_hold = r, r, math.max(Wx.hud_hold, 9.0)
			vise.log("ViceWaves clima: restaurado pos-missao -> " .. r)
		end
		return
	end
	if Wx.diary == nil then
		Wx.open_diary()
	end

	-- Dia novo: a hora do nosso dia (5h as 5h) voltou para tras.
	local dh = Wx.day_hour()
	if Wx.last_dh ~= nil and dh < Wx.last_dh - 1.0 then
		Wx.pick_day()
	end
	Wx.last_dh = dh

	if Wx.pending_id ~= "" then
		Wx.pending_timer -= dt
		if Wx.pending_timer <= 0.0 then
			Wx.commit_manual()
		end
	end

	-- Dormiu / Wasted: o relogio saltou 2h ou mais.
	local cur_mins = Wx.hud_hour * 60 + Wx.hud_min
	local jump = if Wx.last_clock_mins >= 0 then (cur_mins - Wx.last_clock_mins) % 1440 else 0
	Wx.last_clock_mins = cur_mins
	if jump >= 120 and jump <= 1320 then
		Wx.pending_id = ""
		Wx.manual_preset = ""
		Wx.spell = nil
		if Wx.boost then
			Wx.goal = Wx.script_goal(0.0)
			local ok_f, faded = pcall(vise.native.call, "CAMERA::IS_SCREEN_FADED_OUT", "->b")
			if ok_f and faded == true then
				Wx.go(Wx.goal, 1.0) -- tela preta: troca ja, ninguem ve
			end
			Wx.hud_hold = math.max(Wx.hud_hold, 9.0)
		end
	end

	if Wx.active then
		Wx.follow(dt)
		-- Granizo e furacao podem vir sem raio do proprio jogo; na tempestade comum os raios sao os
		-- dele (o clarao extra que o mod mandava parecia o ceu piscando).
		if Wx.step == nil and (Wx.cur_preset == "hail_storm" or Wx.cur_preset == "hurricane") then
			Wx.lightning_timer -= dt
			if Wx.lightning_timer <= 0.0 then
				Wx.lightning_timer = Wx.rnd(18.0, 45.0)
				pcall(vise.native.call, "MISC::FORCE_LIGHTNING_FLASH", "->")
				Guard.flash = true
			end
		end
	end

	if not Wx.boost and Wx.manual_preset == "" and Wx.pending_id == "" then
		Wx.finish("desligado")
		return
	end
	if Wx.boost then
		Wx.listen(dt)
		if Wx.active then
			Wx.balance(dt)
		end
	end

	Wx.hold = math.max(0.0, Wx.hold - dt)
	if Wx.step ~= nil or Wx.pending_id ~= "" or (Wx.hold > 0.0 and Wx.manual_preset == "") then
		return
	end

	local secs, dwell = Wx.STEP_AUTO, 30.0
	if Wx.manual_preset ~= "" then
		Wx.goal, secs, dwell = Wx.manual_preset, Wx.STEP_MANUAL, 1.0
	elseif Wx.spell ~= nil then
		Wx.goal = Wx.spell.goal
		if Wx.spell.quick then
			secs, dwell = Wx.STEP_QUICK, 2.0
		end
	else
		Wx.goal = Wx.script_goal(0.0)
	end

	if not Wx.active then
		-- Assumindo o ceu do jogo: se ele esta no meio de uma mistura, espera ela acabar.
		local live, alone = Wx.live()
		Wx.take_wait += dt
		if not alone and Wx.take_wait < (if Wx.manual_preset ~= "" then 4.0 else 900.0) then
			return
		end
		if not alone then
			vise.log("ViceWaves ceu: o jogo nao parou de misturar; assumindo assim mesmo")
		end
		Wx.take_wait = 0.0
		Wx.cur_preset = live or "sun_clouds"
		-- Se o roteiro ja quer o clima que esta la, so segura ele (senao o ciclo do jogo continua
		-- misturando por baixo e o degrau seguinte daria um salto).
		Wx.go(Wx.next_step(Wx.cur_preset, Wx.goal), if Wx.cur_preset == Wx.goal then 10.0 else secs)
		return
	end
	if Wx.cur_preset == Wx.goal or Wx.rest < dwell then
		return
	end
	local nxt = Wx.next_step(Wx.cur_preset, Wx.goal)
	-- Depois da chuva de dia, as vezes o sol abre com ela ainda caindo.
	if Wx.cur_preset == "overcast_drizzle" and nxt == "overcast" and Wx.manual_preset == ""
		and Wx.hud_hour >= 8 and Wx.hud_hour <= 17 and Wx.goal ~= "overcast" and math.random() < 0.5 then
		nxt = "sunshower"
	end
	Wx.go(nxt, secs)
end

-- Som do carro ouvido de fora, com cada abertura virando uma boca de som: porta aberta do seu lado
-- soa clara, do outro lado a lataria tapa; o porta-malas joga o grave para tras.
-- Devolve: quanto o som sai para o jogador (0..1) e quanto grave extra ele ouve (dB).
Guard.MOUTHS = {
	{ 0, -0.95, 0.31, 0.92 }, -- porta, direcao no carro (x = direita, y = frente), forca
	{ 1, 0.95, 0.31, 0.92 },
	{ 2, -0.95, -0.31, 0.88 },
	{ 3, 0.95, -0.31, 0.88 },
	{ 5, 0.0, -1.0, 1.0 },
}
function Guard.car_mouths(veh: string, px: number, py: number, pz: number, whole: number): (number, number)
	local ok, x, y = pcall(vise.native.call, "ENTITY::GET_OFFSET_FROM_ENTITY_GIVEN_WORLD_COORDS", "h,v3->v3", veh, px, py, pz)
	if not ok or type(x) ~= "number" or type(y) ~= "number" or whole >= 0.99 then
		return whole, 0.0 -- moto, carro aberto, ou o jogo nao respondeu: como antes
	end
	local len = math.max(0.1, math.sqrt(x * x + y * y))
	local best, doors, trunk = 0.0, 0.0, 0.0
	local seen = Guard.doors(veh)
	for _, m in ipairs(Guard.MOUTHS) do
		local ratio = if seen.gone[m[1]] then 1.0 else seen.ratio[m[1]]
		if ratio > 0.02 then
			-- Uma fresta ja deixa passar bastante: a raiz faz o som "abrir" logo no comeco do movimento.
			local size = math.sqrt(ratio) * m[4]
			local facing = clamp((x * m[2] + y * m[3]) / len, -1.0, 1.0)
			best = math.max(best, size * (0.62 + 0.38 * facing))
			doors += size
			if m[1] == 5 then
				trunk = size * (0.55 + 0.45 * facing)
			end
		end
	end
	-- Cada abertura a mais solta um pouco mais (as quatro portas + porta-malas = festa no posto).
	local open = clamp(best + math.max(0.0, doors - 1.0) * 0.05, 0.0, 1.0)
	-- Sem porta aberta, o que sobra e capota e vidro quebrado, que soltam som para todo lado.
	if doors <= 0.02 then
		open = math.max(open, whole)
	end
	-- Carro fechado perto: so a batida atravessa a lataria. Porta-malas: o subwoofer aparece.
	local near = clamp(1.0 - (len - 2.0) / 9.0, 0.0, 1.0)
	local bass = math.max(4.0 * (1.0 - open) * near, 7.0 * trunk)
	return open, math.floor(bass + 0.5)
end

-- Batida do carro: a musica do mod NUNCA para por causa dela (o chiado curto e do Guard.crash_force).
-- So anotamos a hora da pancada, porque nela o radio do proprio jogo pode desligar sozinho por um
-- tempo. O mod entendia "o jogador desligou o radio" e parava a musica; uma estacao escolhida no
-- F3 nem voltava depois.
-- Imersao: o som reage ao corpo e ao mundo. [E] no F3 liga e desliga tudo.
-- Regra da casa: nada aqui para, pausa ou troca a musica. So mexe em volume e abafado, dentro de
-- limites pequenos, e tudo volta sozinho ao normal.
Guard.im = {
	on = vise.storage.get("imersao") ~= false,
	peak = 0.0, x = 0.0, y = 0.0, z = 0.0, veh = nil, crash_cd = 0.0, crash_heat = 0.0,
	loud = 0.0, away = 0.0, ear = 0.0, ear_cd = 0.0,
	crowd = 1.0,
}

-- Forca da batida (0 = nao bateu). Pancada e perder mais de 16 km/h de uma vez, bem mais rapido
-- do que qualquer freada. Teleporte, troca de carro e jogo engasgado nao contam.
function Guard.crash_force(im: any, veh: any, speed: number, x: number, y: number, z: number, dt: number): number
	im.crash_cd = math.max(0.0, im.crash_cd - dt)
	im.crash_heat = math.max(0.0, im.crash_heat - dt / 25.0)
	local step = math.sqrt((x - im.x) ^ 2 + (y - im.y) ^ 2 + (z - im.z) ^ 2)
	local jumped = im.veh ~= veh or step > im.peak * dt * 3.0 + 12.0
	im.x, im.y, im.z, im.veh = x, y, z, veh
	if jumped or not (speed >= 0.0) then
		im.peak = if speed >= 0.0 then speed else 0.0
		return 0.0
	end
	local before = im.peak
	im.peak = math.max(speed, before - 40.0 * dt)
	local lost = im.peak - speed
	if before < 7.0 or lost < 4.5 then
		return 0.0
	end
	im.peak = speed
	if im.crash_cd > 0.0 then
		return 0.0
	end
	-- Quem bate o tempo todo nao pode ouvir chiado o tempo todo.
	im.crash_heat += 1.0
	im.crash_cd = 3.0 + 6.0 * math.max(0.0, im.crash_heat - 1.0)
	return math.clamp(0.35 + (lost - 4.5) / 16.0, 0.35, 1.0)
end

-- Cada carro com seu som. `hpf`/`lpf` cortam grave e agudo, `eq` levanta uma faixa, `trunk` e
-- quanto grave o porta-malas joga para fora e `reach` quantos metros a mais o som alcanca.
Guard.VOICES = {
	comum = { nome = "comum", hpf = 40, lpf = 16200, eq = { 0, 0.0, 1.0 }, trunk = 1.0, reach = 0.0 },
	fuleiro = { nome = "caixinha", hpf = 150, lpf = 7000, eq = { 1700, 3.0, 0.8 }, trunk = 0.35, reach = -6.0 },
	trabalho = { nome = "de trabalho", hpf = 100, lpf = 9500, eq = { 1400, 1.5, 0.8 }, trunk = 0.6, reach = -3.0 },
	grave = { nome = "de grave", hpf = 0, lpf = 0, eq = { 62, 4.0, 0.7 }, trunk = 1.3, reach = 4.0 },
	limpo = { nome = "de primeira", hpf = 0, lpf = 0, eq = { 55, 2.5, 0.7 }, trunk = 1.15, reach = 3.0 },
}
-- Tipo do carro (0 a 29) e velocidade maxima que o jogo informa (m/s). Sem certeza = comum.
function Guard.voice_of(class: any, top: any): any
	local V = Guard.VOICES
	if type(class) ~= "number" then
		return V.comum
	end
	if class == 2 or class == 4 or class == 9 or class == 29 then
		return V.grave -- SUV, muscle, off-road, picape
	elseif class == 6 or class == 7 then
		return V.limpo
	elseif class == 8 or class == 22 or class == 23 then
		return V.fuleiro -- moto, buggy, carrinho: alto-falante pequeno
	elseif class == 10 or class == 11 or class == 12 or class == 17 or class == 18 or class == 19 or class == 20 then
		return V.trabalho
	elseif class == 0 or class == 1 or class == 3 or class == 5 then
		-- Entre os carros de rua, os mais lentos sao os velhos e baratos.
		if type(top) == "number" and top > 8.0 and top < 36.0 then
			return V.fuleiro
		end
	end
	return V.comum
end

-- Amassado de 0 a 1. O jogo pode responder em 0..1 ou 0..1000; zero ou sem sentido = nao mexe.
function Guard.rattle_of(body: any): number
	if type(body) ~= "number" or body ~= body or body <= 0.001 then
		return 0.0
	end
	local b = if body > 1.5 then body / 1000.0 else body
	return math.clamp((0.62 - b) / 0.45, 0.0, 1.0)
end

-- Vento na cabine aberta, a partir de uns 60 km/h.
function Guard.wind_of(open: number, kmh: number): number
	if not (kmh >= 0.0) then
		return 0.0
	end
	return math.clamp((open - 0.2) / 0.7, 0.0, 1.0) * math.clamp((kmh - 60.0) / 110.0, 0.0, 1.0)
end

-- O carro em que o jogador esta (ou de onde o som vem). Pergunta ao jogo so quando troca de carro.
function Guard.voice_now(veh: string): any
	if Guard.voice_veh ~= veh then
		Guard.voice_veh = veh
		local ok_c, class = pcall(vise.native.call, "VEHICLE::GET_VEHICLE_CLASS", "h->i32", veh)
		local ok_t, top = pcall(vise.native.call, "VEHICLE::GET_VEHICLE_ESTIMATED_MAX_SPEED", "h->f32", veh)
		local ok_b, body = Guard.ask("VEHICLE::GET_VEHICLE_BODY_HEALTH", "h->f32", veh)
		local ok_m, model = pcall(vise.native.call, "ENTITY::GET_ENTITY_MODEL", "h->u64", veh)
		Guard.voice = Guard.voice_of(ok_c and class, ok_t and top)
		vise.log(string.format("ViceWaves carro: som %s (modelo=%s tipo=%s maxima=%s lataria=%s)", Guard.voice.nome,
			tostring(ok_m and model), tostring(ok_c and class), tostring(ok_t and top), tostring(ok_b and body)))
	end
	return Guard.voice
end

-- Manda lataria e vento para o som, so quando mudam de verdade.
Guard.wear_sent = { 0.0, 0.0 }
function Guard.send_wear(rattle: number, wind: number)
	local s = Guard.wear_sent
	if math.abs(rattle - s[1]) > 0.05 or math.abs(wind - s[2]) > 0.05 or (rattle == 0.0 and s[1] > 0.0) or (wind == 0.0 and s[2] > 0.0) then
		s[1], s[2] = rattle, wind
		emit_cmd({ action = "car_wear", rattle = rattle, wind = wind })
	end
end

-- Radio na tempestade: um estalo de raio distante de vez em quando (o jogo nao avisa os raios dele).
function Guard.zap_step(im: any, storm: boolean, dt: number): number
	if not storm then
		im.zap_t = nil
		return 0.0
	end
	im.zap_t = (im.zap_t or (12.0 + math.random() * 20.0)) - dt
	if im.zap_t > 0.0 then
		return 0.0
	end
	im.zap_t = 18.0 + math.random() * 37.0
	return 0.15 + 0.45 * math.random()
end

-- Ouvido de balada: depois de uns minutos de som alto, a rua fica um pouco abafada por 20 s.
-- Devolve quanto abafar e por quanto multiplicar o volume.
function Guard.ear_step(im: any, in_club_sound: boolean, dt: number): (number, number)
	im.ear_cd = math.max(0.0, im.ear_cd - dt)
	if in_club_sound then
		im.loud = math.min(600.0, im.loud + dt)
		im.away = 0.0
		im.ear = 0.0
	else
		im.away += dt
		if im.away >= 1.5 and im.loud > 0.0 then
			if im.loud >= 180.0 and im.ear_cd <= 0.0 then
				im.ear = math.clamp(im.loud / 480.0, 0.4, 1.0)
				im.ear_cd = 1200.0
				im.loud = 0.0
			elseif im.away >= 60.0 then
				im.loud = 0.0
			end
		end
		im.ear = math.max(0.0, im.ear - dt / 22.0)
	end
	return 0.32 * im.ear, 1.0 - 0.14 * im.ear
end

-- Chuva tira gente da rua, aos poucos; quando passa, as pessoas voltam. Boate, loja e missao nunca
-- mudam (so mexe em quem anda sem rumo). Devolve a parte das pessoas que fica.
function Guard.crowd_step(im: any, rain: number, free: boolean, dt: number): number
	local target = if free and im.on then 1.0 - 0.55 * math.clamp((rain - 0.15) / 0.6, 0.0, 1.0) else 1.0
	local speed = if target < im.crowd then dt / 45.0 else dt / 30.0
	im.crowd = if target < im.crowd then math.max(target, im.crowd - speed) else math.min(target, im.crowd + speed)
	return im.crowd
end

function Guard.note_hit(veh: string)
	local ok_b, body = Guard.ask("VEHICLE::GET_VEHICLE_BODY_HEALTH", "h->f32", veh)
	local ok_s, spd = Guard.ask("ENTITY::GET_ENTITY_SPEED", "h->f32", veh)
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

-- Grave que se sente: o controle treme e a luz do carro pisca com o bumbo. O plugin conta as
-- pancadas do som ja com distancia e parede (`vicewaves:kick`), e so enquanto alguem precisa delas.
Guard.feel = {
	src = nil, veh = nil, on = false, tremor = vise.storage.get("tremor") ~= false,
	kick = 0.0, kick_at = -9.0, flash_at = -9.0, lit = nil, lit_until = 0.0, dip = false,
	pad_at = -999.0, pad_cd = 0.0, said = {},
}
do
	local ev: any = (vise :: any).events
	if type(ev) == "table" and type(ev.on) == "function" then
		pcall(ev.on, "vicewaves:cars", function(msg: any)
			if type(msg) ~= "table" then
				return
			end
			Guard.cars_read(msg.c)
			for _, c in ipairs(Guard.cars) do
				if c[19] == msg.k and type(msg.s) == "string" and Guard.heard[msg.k] == nil then
					Guard.hear(msg.k, msg.s, c[4])
				end
			end
		end)
		pcall(ev.on, "vicewaves:kick", function(msg: any)
			local s = if type(msg) == "table" then tonumber(msg.s) else nil
			if s ~= nil and s == s then
				Guard.feel.kick, Guard.feel.kick_at = math.clamp(s, 0.0, 1.0), Guard.clock
			end
		end)
	end
end

-- Pede ao jogo e anota no log so a primeira resposta de cada comando (para saber o que funcionou).
function Guard.feel_call(name: string, sig: string, ...: any)
	local ok, err = pcall(vise.native.call, name, sig, ...)
	if Guard.feel.said[name] == nil then
		Guard.feel.said[name] = true
		vise.log("ViceWaves grave: " .. name .. if ok then " ok" else " falhou: " .. tostring(err))
	end
end

-- Apaga o que a batida acendeu e devolve os farois ao carro.
function Guard.lights_back()
	local f = Guard.feel
	local veh = f.lit
	if veh == nil then
		return
	end
	f.lit = nil
	if vise.native.handle_valid(veh) then
		Guard.feel_call("VEHICLE::SET_VEHICLE_INTERIORLIGHT", "h,b->", veh, false)
		Guard.feel_call("VEHICLE::SET_VEHICLE_BRAKE_LIGHTS", "h,b->", veh, false)
		if f.dip then
			Guard.feel_call("VEHICLE::_SET_VEHICLE_LIGHTS_FORCED_OFF", "h,b->", veh, false)
		end
	end
	f.dip = false
end

-- Porta-malas aberto, carro parado e voce do lado de fora.
function Guard.party_car(f: any): string?
	local veh = f.veh
	if f.src ~= "car" or in_vehicle or veh == nil or not vise.native.handle_valid(veh) then
		return nil
	end
	local d = Guard.doors(veh)
	if d.bare or (d.ratio[5] or 0.0) < 0.3 then
		return nil
	end
	local ok, v = Guard.ask("ENTITY::GET_ENTITY_SPEED", "h->f32", veh)
	return if ok and type(v) == "number" and v < 0.5 then veh else nil
end

-- Quem joga no teclado nao quer o controle tremendo em cima da mesa.
function Guard.pad_in_hand(f: any, dt: number): boolean
	f.pad_cd -= dt
	if f.pad_cd <= 0.0 then
		f.pad_cd = 0.2
		local ok, moved = pcall(function(): boolean
			if not vise.input.pad_connected() then
				return false
			end
			for _, a in ipairs({ "LX", "LY", "RX", "RY" }) do
				if math.abs(tonumber(vise.input.pad_axis(a)) or 0.0) > 0.3 then
					return true
				end
			end
			return false
		end)
		if ok and moved then
			f.pad_at = Guard.clock
		end
	end
	return Guard.clock - f.pad_at < 120.0
end

function Guard.feel_step(dt: number)
	local f = Guard.feel
	local free = state.connected and mod_enabled and Guard.im.on and not game_paused and not grid_open
		and not loading_screen_active and state.mission_active ~= true and not dialogue_active
		and state.playing and not state.paused and last_auto_pause ~= true
	local party = if free then Guard.party_car(f) else nil
	local in_hand = Guard.pad_in_hand(f, dt)
	local shake = free and f.tremor and in_hand and not in_vehicle and (f.src == "club" or party ~= nil)
	local want = party ~= nil or shake
	if want ~= f.on or not state.connected then
		if state.connected then
			emit_cmd({ action = "feel", on = want })
		end
		f.on = want and state.connected
	end
	if f.lit ~= nil then
		if f.lit ~= party or Guard.clock >= f.lit_until then
			Guard.lights_back()
		else
			Guard.feel_call("VEHICLE::SET_VEHICLE_BRAKE_LIGHTS", "h,b->", f.lit, true) -- vale so por um quadro
		end
	end
	if not want or f.kick <= 0.0 then
		f.kick = 0.0
		return
	end
	local force = f.kick
	f.kick = 0.0
	if Guard.clock - f.kick_at > 0.15 then
		return
	end
	if shake then
		-- Tiro, briga, mira e policia: a vibracao e do jogo.
		local ped = vise.native.call("PLAYER::GET_PLAYER_PED", "i32->h", 0)
		local busy = false
		for _, q in ipairs({ "PED::IS_PED_SHOOTING", "PED::IS_PED_IN_MELEE_COMBAT", "PED::IS_PED_RAGDOLL" }) do
			local ok, r = pcall(vise.native.call, q, "h->b", ped)
			busy = busy or (ok and r == true)
		end
		local ok_a, aim = pcall(vise.native.call, "PLAYER::IS_PLAYER_FREE_AIMING", "i32->b", 0)
		local ok_w, stars = pcall(vise.native.call, "PLAYER::GET_PLAYER_WANTED_LEVEL", "h->i32", ped)
		busy = busy or (ok_a and aim == true) or (ok_w and type(stars) == "number" and stars > 0)
		local push = force * clamp(state.volume, 0.0, 1.0) * (if party ~= nil then 0.85 else 1.0)
		if not busy and push > 0.05 then
			Guard.feel_call("PAD::SET_CONTROL_SHAKE", "i32,i32,i32->", 0, math.floor(60 + 50 * push), math.floor(20 + 100 * push))
		end
	end
	-- No maximo duas piscadas por segundo, em qualquer musica: mais que isso faz mal a quem tem epilepsia.
	if party ~= nil and force > 0.04 and Guard.clock - f.flash_at >= 0.5 then
		f.flash_at = Guard.clock
		f.lit, f.lit_until = party, Guard.clock + 0.16
		Guard.feel_call("VEHICLE::SET_VEHICLE_INTERIORLIGHT", "h,b->", party, true)
		Guard.feel_call("VEHICLE::SET_VEHICLE_BRAKE_LIGHTS", "h,b->", party, true)
		-- De noite os farois ja estao acesos: eles apagam por um instante.
		f.dip = (Wx.hud_hour >= 19 or Wx.hud_hour < 6) and VehicleHelpers.is_engine_running(party) == true
		if f.dip then
			Guard.feel_call("VEHICLE::_SET_VEHICLE_LIGHTS_FORCED_OFF", "h,b->", party, true)
		end
	end
end

-- Agenda da balada: cada noite com seu tema, com aviso e icone no mapa. Um horario do clubs.json
-- marcado para aquele dia vale mais do que a agenda. A noite vai ate a madrugada do dia seguinte.
Guard.NIGHTS = {
	{ day = 3, from = 20, to = 25, name = "Quarta do Forró", place = "Thrillbilly Mud Club", x = -3870.3, y = 4975.3, z = 17.5, st = { "15_Forro", "10_Forro_e_Sertanejo" } },
	{ day = 4, from = 21, to = 27, name = "Noite Latina", place = "LUV", x = 2010.8, y = 1169.4, z = 2.1, st = { "14_Leonida_305" } },
	{ day = 5, from = 22, to = 28, name = "Sexta do Funk", place = "NINE1NINE", x = -676.77, y = 499.45, z = 2.86, st = { "06_Baile_da_Rua" } },
	{ day = 6, from = 21, to = 27, name = "Sábado Anos 80", place = "The Vault", x = -772.2, y = 472.9, z = 4.4, st = { "02_Rewind_80_90" } },
	{ day = 6, from = 23, to = 25, name = "Noite de Anime", place = "NINE1NINE", x = -676.77, y = 499.45, z = 2.86, st = { "13_Anime" } },
	{ day = 0, from = 20, to = 25, name = "Domingo Anos 2000", place = "LUV", x = 2010.8, y = 1169.4, z = 2.1, st = { "01_CDR_2000" } },
}

function Guard.night_station(n: any): string?
	for _, id in ipairs(n.st) do
		if club_station_playable(id) then
			return id
		end
	end
	return nil
end

-- Radio do tema desta boate agora, se houver.
function Guard.night_here(x: number, y: number): string?
	local day, h = Guard.night_day, Guard.night_h
	if day == nil or not Guard.im.on then
		return nil
	end
	for _, n in ipairs(Guard.NIGHTS) do
		if n.day == day and h >= n.from and h < n.to and (n.x - x) ^ 2 + (n.y - y) ^ 2 < 400.0 then
			return Guard.night_station(n)
		end
	end
	return nil
end

function Guard.blip_drop(n: any)
	if n.blip == nil then
		return
	end
	-- O jogo so tira o icone no turno do script que o criou: tenta de novo ate sumir.
	local b = buffer.create(4)
	buffer.writei32(b, 0, n.blip)
	pcall(vise.native.call, "MAP::REMOVE_BLIP", "buf->", b)
	n.tries = (n.tries or 0) + 1
	if buffer.readi32(b, 0) == 0 or n.tries > 1800 then
		n.blip, n.tries = nil, nil
	end
end

function Guard.nights_step(dt: number)
	Guard.nights_cd = (Guard.nights_cd or 3.0) - dt
	local due = Guard.nights_cd <= 0.0
	if due then
		Guard.nights_cd = 1.0
	end
	local open = state.connected and mod_enabled and Guard.im.on and state.mission_active ~= true and not loading_screen_active
	local day, h = Guard.night_day or -1, Guard.night_h or 0.0
	if due and open then
		local ok_d, dow = pcall(vise.native.call, "CLOCK::GET_CLOCK_DAY_OF_WEEK", "->i32")
		local ok_h, hh = pcall(vise.native.call, "CLOCK::GET_CLOCK_HOURS", "->i32")
		if not (ok_d and ok_h and type(dow) == "number" and type(hh) == "number") then
			return
		end
		day, h = dow, hh
		if h < 6 then
			day, h = (day + 6) % 7, h + 24
		end
		Guard.night_day, Guard.night_h = day, h
	end
	for i, n in ipairs(Guard.NIGHTS) do
		local live = open and n.day == day and h >= n.from - 1 and h < n.to and #state.stations > 0
			and Guard.night_station(n) ~= nil and not club_is_original(n.x, n.y, n.z)
		if not live then
			Guard.blip_drop(n)
			if n.day ~= day then
				n.told = nil
			end
		elseif due then
			if n.blip == nil and not n.failed then
				local ok, id = pcall(vise.native.call, "MAP::BLIP_ADD_FOR_COORDS", "u32,v3->i32", 0xDCE5CDF5, n.x, n.y, n.z) -- icone de boate do jogo
				if ok and type(id) == "number" and id ~= 0 then
					n.blip = id
					local label = vise.joaat("VW_NOITE_" .. i)
					pcall(vise.native.call, "VISE::_SET_TEXT_LABEL", "u32,buf->b", label, make_nul_buf(n.name))
					pcall(vise.native.call, "MAP::_BLIP_SET_TEXT_BY_HASH", "i32,u32->", id, label)
				else
					n.failed = true
					vise.log("ViceWaves agenda: o jogo nao criou o icone de " .. n.place)
				end
			end
			if not n.told and h >= n.from and h < n.to - 1 and not game_paused and not grid_open and not dialogue_active then
				n.told = true
				vise.log("ViceWaves agenda: " .. n.name .. " / " .. n.place)
				emit_cmd({
					action = "show_toast",
					title = n.name,
					subtitle = string.format("Hoje na %s, até as %dh. Está no mapa.", n.place, n.to % 24),
					accent = "#ff4d94",
				})
				break -- um aviso por vez
			end
		end
	end
end

-- Boletim do tempo: a radio conta o que o roteiro do dia vai trazer. Uma vez de manha e outra pouco
-- antes de o tempo virar. So fala do que vai acontecer mesmo: com o clima na mao do jogador, da
-- musica ou da missao, ela fica quieta.
Wx.TALK = { -- hora do roteiro e assunto (as mesmas horas de Wx.DAYS)
	mormaco = { { 14.5, "perto_temporal" } },
	passageira = { { 12.5, "perto_chuva" } },
	noite_de_chuva = { { 20, "perto_chuva" } },
	noite_de_neblina = { { 23, "perto_neblina" } },
	furacao = { { 13.5, "perto_chuva" }, { 16.5, "perto_furacao" }, { 18.5, "fim_furacao" } },
}
Wx.MORNING_END = { cinza = 8.0, manha_de_neblina = 7.2 } -- nesses dias o tempo ja comeca fechado
Wx.GAME_HOUR = 120.0 -- segundos de verdade em uma hora do jogo

function Wx.talk_pick(kind: string, shift: number, h: number, told: any): (string?, number)
	local morning = Wx.MORNING_END[kind] or 11.0
	if not told.manha and h >= 5.3 and h < morning then
		return "manha_" .. kind, (morning - h) * Wx.GAME_HOUR
	end
	for i, e in ipairs(Wx.TALK[kind] or {}) do
		local lead = e[1] + shift - h
		if not told[i] then
			if e[2] == "fim_furacao" then
				if lead <= -0.4 and lead > -1.3 then
					return e[2], (lead + 1.3) * Wx.GAME_HOUR
				end
			elseif lead >= 0.55 and lead <= 1.4 then
				return e[2], (lead - 0.3) * Wx.GAME_HOUR
			end
		end
	end
	return nil, 0.0
end

function Wx.talk_step(dt: number)
	Wx.talk_cd = (Wx.talk_cd or 5.0) - dt
	if Wx.talk_cd > 0.0 or Wx.diary == nil then
		return
	end
	Wx.talk_cd = 1.0
	local d = Wx.diary
	local key = string.format("%s|%.2f", d.kind, d.shift)
	if Wx.told == nil or Wx.told.key ~= key then
		-- Fechou e abriu o jogo no mesmo dia: nao repete o que ja contou.
		local ok, raw = pcall(vise.storage.get, "wx_told")
		Wx.told = { key = key }
		if ok and type(raw) == "string" and string.sub(raw, 1, #key + 1) == key .. "|" then
			for _, k in ipairs(string.split(string.sub(raw, #key + 2), ",")) do
				if k ~= "" then
					Wx.told[tonumber(k) or k] = true
				end
			end
		end
	end
	if not (state.connected and mod_enabled and Guard.im.on and Wx.boost and Wx.active and Wx.manual_preset == "" and Wx.spell == nil)
		or state.mission_active == true or game_paused or dialogue_active or loading_screen_active
		or not state.playing or state.paused or state.auto_paused or state.active_mode == "podcast"
		or state.active_station == nil or active_club_station ~= nil or Wx.hud_hour < 0
	then
		return
	end
	local h = Wx.day_hour()
	local topic, secs = Wx.talk_pick(d.kind, d.shift, h, Wx.told)
	if topic == nil then
		return
	end
	if (topic == "perto_chuva" or topic == "perto_temporal") and Wx.WET[Wx.cur_preset] then
		return
	end
	if string.sub(topic, 1, 6) == "manha_" then
		Wx.told.manha = true
	else
		for i, e in ipairs(Wx.TALK[d.kind]) do
			if e[2] == topic then
				Wx.told[i] = true
			end
		end
	end
	local list = {}
	for k in pairs(Wx.told) do
		if k ~= "key" then
			table.insert(list, tostring(k))
		end
	end
	pcall(vise.storage.set, "wx_told", key .. "|" .. table.concat(list, ","))
	emit_cmd({ action = "weather_talk", topic = topic, secs = secs })
	vise.log(string.format("ViceWaves boletim: %s (vale por %.0f s)", topic, secs))
end

function Guard.extras(dt: number)
	for _, f in ipairs({ Guard.feel_step, Guard.nights_step, Wx.talk_step }) do
		local ok, err = pcall(f, dt)
		if not ok and Guard.extras_err ~= tostring(err) then
			Guard.extras_err = tostring(err)
			vise.log("ViceWaves aviso recuperado (extras): " .. Guard.extras_err)
		end
	end
end

function Guard.send_weather_fx()
	emit_cmd({ action = "set_weather_fx", storm_sky = Guard.storm_sky == true, no_heat_haze = Guard.no_heat_haze == true })
end

local function poll_game_state(dt: number)
	Guard.feel.src = nil
	if last_select_req_timer > 0 then
		last_select_req_timer = math.max(0.0, last_select_req_timer - dt)
	end
	if state.connected and not Guard.menu_music_sent then
		Guard.menu_music_sent = true
		emit_cmd({ action = "set_menu_music", enabled = Guard.menu_music == true })
	end
	if state.connected and not Guard.weather_fx_sent then
		Guard.weather_fx_sent = true
		Guard.send_weather_fx()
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
	local spatial_acoustic_mode = 0 -- 0=CarCabin, 1=ClubPA, 2=SmallSpeaker, 3=VenueAmbient, 4=OutdoorPA, 5=Headphones, 6=carro ouvido de fora
	local spatial_reverb = 0.0
	local spatial_native_lpf = 0
	local spatial_native_hpf = 0
	Guard.lq, Guard.hq = 0.0, 0.0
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
			if Guard.vaga ~= idx_num then
				Guard.vaga = idx_num
				vise.log("ViceWaves vaga " .. idx_num)
			end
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
			mapped = Guard.same_radio(veh, mapped)
			local mine = if mapped ~= nil then Guard.car_at(px, py, pz) else nil
			if mine ~= nil and mapped ~= nil then
				Guard.hear(mine[19], mapped.station_id, mine[4])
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
			Guard.feel.src = "club"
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
											if state.we_vt_kind == 3 and (state.we_occ_pct or 0) == 0 then
												Guard.box_seen({ state.we_lpf_hz, state.we_hpf_hz, state.we_eq0_hz, state.we_eq0_db, state.we_eq0_q, state.we_eq1_hz, state.we_eq1_db, state.we_eq1_q })
											end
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
								elseif world_radio_owned and d >= obj_max_r + 2.0 then
									-- Longe do radinho a musica dele acaba. (No modo fone ela passava a seguir o
									-- jogador a 100%, por mais longe que fosse.)
									world_radio_owned = false
									emit_cmd({ action = "stop" })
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
			-- Quem escolheu a estacao no F3 e esta de fone nao perde a musica ao passar por uma caixa da rua.
			local own_headphones = not car_only and f3_manual_owned
			if not spatial_active and has_ped_pos and Guard.club_stopped_key == nil and not own_headphones then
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
					if d < PORTABLE_SPEAKER_RANGE then
						want_frontend_mute = true
						spatial_active = true
						spatial_acoustic_mode = 2
						-- A mesma curva do jogo e, depois que voce passa por uma caixinha dele, o mesmo corte.
						local box = Guard.box
						spatial_gain = 0.82 * Guard.game_gain(d, 1.0) * (1.0 - Guard.occ * 0.40)
						spatial_pan = p_val
						spatial_muffle = Guard.occ * 0.30
						if type(box) == "table" and #box == 8 then
							spatial_native_lpf, spatial_native_hpf = box[1], box[2]
							spatial_eq0_hz, spatial_eq0_db, spatial_eq0_q = box[3], box[4], box[5]
							spatial_eq1_hz, spatial_eq1_db, spatial_eq1_q = box[6], box[7], box[8]
						end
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
							then Guard.same_radio(last_radio_veh, wheel_by_hash[veh_st_hash])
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
								-- Fechado, so quem esta perto escuta; com as portas e o porta-malas abertos o som vai longe.
								local veh_open, veh_bass = Guard.car_mouths(last_radio_veh, px, py, pz, state.veh_openness(last_radio_veh))
								local voice = if Guard.voices then Guard.voice_now(last_radio_veh) else Guard.VOICES.comum
								veh_bass = math.floor(math.min(veh_bass * voice.trunk, 9.0) + 0.5)
								-- `gc`: a fonte de radio desse carro no proprio jogo. Com ela, os numeros sao os dele.
								local gc = if Guard.own_game then Guard.car_at(vx, vy, vz) else nil
								local veh_range = if gc ~= nil then 60.0 else CAR_EXTERIOR_RANGE + veh_open * (18.0 + voice.reach)
								local d, g_val, p_val, m_val = compute_spatial_3d(
									vx,
									vy,
									vz,
									px,
									py,
									pz,
									1.5,
									veh_range,
									0.85,
									"own_car",
									last_radio_veh,
									dt
								)
								if d < veh_range and (gc ~= nil or g_val > 0.01) then
									if mapped_veh == nil and f3_manual_owned then
										want_frontend_mute = true
										mute_entity_radio(last_radio_veh)
									end
									Guard.feel.src, Guard.feel.veh = "car", last_radio_veh
									spatial_active = true
									-- Som do carro ouvido de fora: varia conforme portas, porta-malas,
									-- capota de conversivel e vidros quebrados.
									if veh_bass >= 1.0 then
										spatial_eq0_hz, spatial_eq0_db, spatial_eq0_q = 62, veh_bass, 0.7
									end
									spatial_native_hpf, spatial_native_lpf = voice.hpf, voice.lpf
									local eff_gain = CAR_EXTERIOR_GAIN + veh_open * (if Guard.doors(last_radio_veh).boat then 0.10 else 0.38)
									local eff_muffle_floor = clamp(CAR_EXTERIOR_MUFFLE * (1.0 - veh_open * 0.78), 0.12, CAR_EXTERIOR_MUFFLE)
									spatial_gain = g_val * eff_gain
									spatial_pan = p_val * 0.8
									spatial_muffle = clamp(eff_muffle_floor + m_val * 0.35, eff_muffle_floor, 0.92)
									if gc ~= nil then
										spatial_acoustic_mode = 6
										spatial_gain = Guard.car_gain(gc, d)
										spatial_muffle = Guard.occ * 0.30
										spatial_native_lpf, Guard.lq, spatial_native_hpf, Guard.hq = gc[8], gc[9], gc[10], gc[11]
										spatial_eq0_hz, spatial_eq0_db, spatial_eq0_q = gc[12], gc[13], gc[14]
										spatial_eq1_hz, spatial_eq1_db, spatial_eq1_q = gc[15], gc[16], gc[17]
									end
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
	local car_rattle, car_wind = 0.0, 0.0

	-- Cutscene / inicio de missao original: pausa suave para nao tocar musica do mod por cima da cena
	local ok_cs, cs_on = Guard.ask("ANIMSCENE::_IS_CUTSCENE_PLAYING", "->b")
	local ok_gc, gc_on = Guard.ask("CAMERA::IS_GAMEPLAY_CAM_RENDERING", "->b")
	local ok_fg, fg_on = pcall(vise.native.call, "AUDIO::_IS_FOREGROUND_MUSIC_EVENT_ACTIVE", "->b")
	local cam_not_gameplay = ok_gc and gc_on == false
	local car_stopped = (not in_vehicle) or (veh == nil)
	if in_vehicle and veh ~= nil then
		local ok_vs, vs = Guard.ask("ENTITY::GET_ENTITY_SPEED", "h->f32", veh)
		car_stopped = not (ok_vs and type(vs) == "number" and vs >= 1.5)
		if Guard.im.on and ok_vs and type(vs) == "number" and has_ped_pos and not game_paused then
			local force = Guard.crash_force(Guard.im, veh, vs, px, py, pz, dt)
			if force > 0.0 and state.connected and veh_audio_active then
				emit_cmd({ action = "car_crash", force = force })
			end
		end
	else
		Guard.im.veh = nil
	end
	local player_dead = false
	if ped ~= nil and vise.native.handle_valid(ped) then
		local ok_dd, dd = pcall(vise.native.call, "PED::IS_PED_DEAD_OR_DYING", "h,b->b", ped, true)
		player_dead = ok_dd and dd == true
	end
	local cutscene_pause = ((ok_cs and cs_on == true) and (cam_not_gameplay or (dialogue_active and car_stopped)))
		or ((ok_fg and fg_on == true) and (state.mission_active == true or cam_not_gameplay))

	if (game_paused or cutscene_pause or player_dead) and not grid_open then
		if Guard.menu_music == true and game_paused and not cutscene_pause and not player_dead and state.playing and not state.paused then
			want_auto_pause, base_gain, out_muffle = false, 0.42, 0.45
		else
			want_auto_pause = true
			base_gain = 0.0
		end
	elseif grid_open then
		want_auto_pause = false
		base_gain = 1.0
		out_acoustic_mode = 5
	elseif in_vehicle then
		if veh_audio_active or (not car_only and f3_manual_owned) then
			want_auto_pause = false
			base_gain = 1.0
			if veh ~= nil and vise.native.handle_valid(veh) and Guard.doors(veh).boat then
				base_gain = 0.70
			end
			out_acoustic_mode = 0
			local veh_open = if veh ~= nil then state.veh_openness(veh) else 0.0
			if Guard.voices and veh ~= nil then
				local voice = Guard.voice_now(veh)
				out_reverb = if veh_open < 0.35 then 0.045 * (1.0 - veh_open * 2.0) else 0.0
				out_native_hpf, out_native_lpf = voice.hpf, voice.lpf
				out_eq0_hz, out_eq0_db, out_eq0_q = voice.eq[1], voice.eq[2], voice.eq[3]
			end
			if Guard.im.on and veh ~= nil then
				local ok_b, body = Guard.ask("VEHICLE::GET_VEHICLE_BODY_HEALTH", "h->f32", veh)
				local ok_v, v = Guard.ask("ENTITY::GET_ENTITY_SPEED", "h->f32", veh)
				car_rattle = Guard.rattle_of(ok_b and body)
				car_wind = Guard.wind_of(veh_open, if ok_v and type(v) == "number" then v * 3.6 else 0.0)
				local storm = Wx.hud_kind == "storm" or Wx.hud_kind == "thunder" or Wx.hud_kind == "hail_storm" or Wx.hud_kind == "hurricane"
				local zap = Guard.zap_step(Guard.im, storm and cur_interior == 0 and state.mission_active ~= true and not game_paused, dt)
				if Guard.flash and state.mission_active ~= true then
					zap = 1.0 -- este raio e do mod: estala na mesma hora do clarao
				end
				if zap > 0.0 and state.connected then
					emit_cmd({ action = "radio_zap", force = zap })
				end
			end
			if Guard.im.on then
				-- Chuva forte no teto: o radio sobe um pouco para continuar perto.
				base_gain *= 1.0 + 0.10 * clamp((Wx.rain - 0.2) / 0.6, 0.0, 1.0) * clamp(1.0 - veh_open, 0.0, 1.0)
			end
			-- Realistic FM signal in tunnels, underground garages, severe storms & dial retuning.
			-- Podcasts (Bluetooth/offline episodes) remain 100% immune.
			local target_fm = 0.0
			if state.active_mode ~= "podcast" and has_ped_pos then
				if cur_interior == 0 then
					-- 10 vezes por segundo bastam: o tunel so conta depois de 0,35 s dentro dele.
					if (state.outside_at or -1.0) + 0.1 <= Guard.clock then
						state.outside_at = Guard.clock
						state.outside_ok, state.outside = pcall(vise.native.call, "INTERIOR::IS_COLLISION_MARKED_OUTSIDE", "v3->b", px, py, pz + 0.5)
					end
					local ok_out, outside = state.outside_ok, state.outside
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
					local ok_rl, rl = Guard.ask("MISC::GET_RAIN_LEVEL", "->f32", nil, 0.5)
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

	-- Debaixo d'agua o ouvido so pega o grave abafado, venha de onde vier (carro afundado incluso).
	local sunk = false
	if ped ~= nil and not grid_open and not want_auto_pause and vise.native.handle_valid(ped) then
		local ok_uw, uw = Guard.ask("PED::IS_PED_SWIMMING_UNDER_WATER", "h->b", ped, 0.1)
		sunk = ok_uw and uw == true
	end
	Guard.sunk = (Guard.sunk or 0.0) + ((if sunk then 1.0 else 0.0) - (Guard.sunk or 0.0)) * clamp(dt * 5.0, 0.0, 1.0)
	if Guard.sunk > 0.02 then
		out_muffle = math.max(out_muffle, 0.90 * Guard.sunk)
		base_gain *= 1.0 - 0.45 * Guard.sunk
		out_reverb *= 1.0 - Guard.sunk
	end

	if not game_paused then
		local ear_muffle, ear_gain = Guard.ear_step(Guard.im,
			spatial_active and not in_vehicle and out_acoustic_mode == 1 and base_gain >= 0.6, dt)
		if Guard.im.on and not grid_open and not want_auto_pause and ear_muffle > 0.01 then
			out_muffle = math.max(out_muffle, ear_muffle)
			base_gain *= ear_gain
		end
		local crowd = Guard.crowd_step(Guard.im, Wx.rain,
			state.mission_active ~= true and cur_interior == 0 and active_club_station == nil, dt)
		if crowd < 0.985 then
			pcall(vise.native.call, "PED::_SET_WANDERING_PED_DENSITY_MULTIPLIER_THIS_FRAME", "f32->", crowd)
		end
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

	Guard.flash = false
	if not state.connected then
		Guard.wear_sent[1], Guard.wear_sent[2] = 0.0, 0.0 -- plugin novo comeca do zero
	else
		Guard.send_wear(car_rattle, car_wind)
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
				native_lq = Guard.lq,
				native_hq = Guard.hq,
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

-- Input handling (tick thread ONLY)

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
		if vise.input.is_down("SHIFT") then Wx.cycle_time() else Wx.cycle_manual() end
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
			if vise.events and vise.events.emit then
				pcall(vise.events.emit, "vicewaves:smart_trunk", { action = "query" })
			end
			emit_ui_state()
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

local function toggle_extra(idx: number)
	if idx == 1 then
		Wx.boost = not Wx.boost
		vise.storage.set("rain_boost", Wx.boost)
		if Wx.boost then Wx.hold = 5.0 end
		emit_cmd({ action = "show_toast", title = "Clima Dinamico [K]", subtitle = if Wx.boost then "Ligado: chuva, temporal, neblina e furacao (fora de missao)" else "Desligado: clima normal do jogo", accent = if Wx.boost then "#38bdf8" else "#94a3b8" })
	elseif idx == 2 then
		Guard.storm_sky = not (Guard.storm_sky == true)
		vise.storage.set("storm_sky", Guard.storm_sky)
		Guard.weather_fx_sent = true
		Guard.send_weather_fx()
		emit_cmd({ action = "show_toast", title = "Ceu Fechado na Chuva [N]", subtitle = if Guard.storm_sky then "Ligado: nuvens fechadas + chuva forte" else "Desligado: nuvens originais", accent = if Guard.storm_sky then "#38bdf8" else "#94a3b8" })
	elseif idx == 3 then
		Guard.no_heat_haze = not (Guard.no_heat_haze == true)
		vise.storage.set("no_heat_haze", Guard.no_heat_haze)
		Guard.weather_fx_sent = true
		Guard.send_weather_fx()
		emit_cmd({ action = "show_toast", title = "Sem Distorcao de Calor [H]", subtitle = if Guard.no_heat_haze then "Ligado: asfalto limpo sem ar tremendo" else "Desligado: calor original", accent = if Guard.no_heat_haze then "#22c55e" else "#94a3b8" })
	elseif idx == 4 then
		Guard.menu_music = not (Guard.menu_music == true)
		vise.storage.set("menu_music", Guard.menu_music)
		Guard.menu_music_sent = true
		emit_cmd({ action = "set_menu_music", enabled = Guard.menu_music })
		emit_cmd({ action = "show_toast", title = "Radio no Mapa/Pausa [P]", subtitle = if Guard.menu_music then "Ligada: continua suave ao abrir o mapa" else "Desligada: pausa no mapa", accent = if Guard.menu_music then "#22c55e" else "#94a3b8" })
	elseif idx == 5 then
		Wx.varied_login = not (Wx.varied_login == true)
		vise.storage.set("varied_login", Wx.varied_login)
		emit_cmd({ action = "show_toast", title = "Entrada Variada [T]", subtitle = if Wx.varied_login then "Ligada: clima e hora variados ao abrir" else "Desligada: mantem o save ao abrir", accent = if Wx.varied_login then "#38bdf8" else "#94a3b8" })
	elseif idx == 6 then
		if Guard.im.on and Guard.feel.tremor then
			Guard.feel.tremor = false
		else
			Guard.im.on = not Guard.im.on
			Guard.feel.tremor = Guard.im.on
		end
		vise.storage.set("imersao", Guard.im.on)
		vise.storage.set("tremor", Guard.feel.tremor)
		emit_cmd({ action = "show_toast", title = "Imersao [E]", subtitle = if not Guard.im.on then "Desligada: som e ruas como antes" elseif Guard.feel.tremor then "Ligada: vento, raio, boletim, agenda e controle no grave" else "Ligada, mas sem o controle tremer", accent = if Guard.im.on then "#22c55e" else "#94a3b8" })
	elseif idx == 7 then
		smart_trunk_mode = if smart_trunk_mode == "manual" then "auto" elseif smart_trunk_mode == "auto" then "off" else "manual"
		if vise.events and vise.events.emit then
			pcall(vise.events.emit, "vicewaves:smart_trunk", { mode = smart_trunk_mode })
		end
		emit_cmd({ action = "show_toast", title = "Smart Trunk [U]", subtitle = if smart_trunk_mode == "auto" then "Automatico: organiza ao abrir e ao guardar" elseif smart_trunk_mode == "manual" then "Manual: aperte A/Shift atras do carro" else "Desligado", accent = if smart_trunk_mode == "auto" then "#10b981" elseif smart_trunk_mode == "manual" then "#3b82f6" else "#94a3b8" })
	end
	emit_ui_state()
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

	if key_pressed("TAB") or pad_pressed("DPAD_UP") then
		f3_section = if f3_section == "radio" then "extras" else "radio"
		extras_scroll = 0
		if f3_section == "extras" and vise.events and vise.events.emit then
			pcall(vise.events.emit, "vicewaves:smart_trunk", { action = "query" })
		end
		emit_ui_state()
		return
	end

	if f3_section == "extras" then
		if key_pressed("LEFT") or pad_pressed("DPAD_LEFT") then
			extras_idx = if extras_idx > 1 then extras_idx - 1 else 7
			extras_scroll = math.floor((extras_idx - 1) / GRID_COLS)
			emit_ui_state()
		elseif key_pressed("RIGHT") or pad_pressed("DPAD_RIGHT") then
			extras_idx = if extras_idx < 7 then extras_idx + 1 else 1
			extras_scroll = math.floor((extras_idx - 1) / GRID_COLS)
			emit_ui_state()
		elseif pad_pressed("LB") or pad_pressed("RB") then
			extras_scroll = if extras_scroll == 0 then 1 else 0
			extras_idx = if extras_scroll == 0 then 1 else 7
			emit_ui_state()
		elseif key_pressed("ENTER") or pad_pressed("A") then
			toggle_extra(extras_idx)
		elseif key_pressed("K") then toggle_extra(1)
		elseif key_pressed("N") then toggle_extra(2)
		elseif key_pressed("H") then toggle_extra(3)
		elseif key_pressed("P") then toggle_extra(4)
		elseif key_pressed("T") then toggle_extra(5)
		elseif key_pressed("E") then toggle_extra(6)
		elseif key_pressed("U") then toggle_extra(7)
		end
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
	elseif key_pressed("E") then toggle_extra(6)
	elseif key_pressed("V") then
		Guard.voices = not Guard.voices
		vise.storage.set("som_por_carro", Guard.voices)
		emit_ui_state()
		emit_cmd({
			action = "show_toast",
			title = "Som dentro do carro [V]",
			subtitle = if Guard.voices then "Cada carro com seu som" else "Igual ao jogo em todos os carros",
			accent = if Guard.voices then "#22c55e" else "#94a3b8",
		})
	elseif key_pressed("K") then toggle_extra(1)
	elseif key_pressed("P") then toggle_extra(4)
	elseif key_pressed("N") then toggle_extra(2)
	elseif key_pressed("H") then toggle_extra(3)
	elseif key_pressed("T") then toggle_extra(5)
	elseif key_pressed("U") then toggle_extra(7)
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
		Guard.unbind_all_pics(g)
		for i = 1, #WHEEL_SLOT_ORDER do
			local sl = wheel_slot_at(i)
			local b = wheel_by_slot[sl]
			if b ~= nil then
				if b.stock_hash ~= 0 then
					pcall(vise.native.call, "VISE::_CLEAR_TEXT_LABEL", "u32->b", b.stock_hash)
					wheel_by_hash[b.stock_hash] = nil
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

-- HUD Rendering (render thread ONLY — 100% TrueType Live Canvases, zero stalls!)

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
	elseif f3_section == "extras" then
		local start_idx = extras_scroll * GRID_COLS + 1
		local end_idx = math.min(7, start_idx + GRID_COLS - 1)
		for idx = start_idx, end_idx do
			local slot_pos = idx - start_idx
			local col = slot_pos % GRID_COLS
			local is_sel = (idx == extras_idx)
			local lift = if is_sel then math.floor(3 * scale) else 0
			local tx = grid_x + col * (tile_size + gap)
			local ty = grid_y - lift
			local tile_entry = tile_canvases[idx - 1]
			if tile_entry ~= nil and tile_entry.station_id == ("__extra_" .. idx) then
				vise.ui.canvas_draw(tile_entry.id, tx, ty, tile_size, tile_size, 1, 1, 1, if is_sel then 1.0 else 0.90)
			else
				vise.ui.draw_rect(tx, ty, tile_size, tile_size, 0.08, 0.085, 0.10, 0.95, 10 * scale)
			end
			if is_sel then
				vise.ui.draw_rect_outline(tx - 1, ty - 1, tile_size + 2, tile_size + 2, 1.0, 1.0, 1.0, 0.94, 10 * scale, 2.2)
			else
				vise.ui.draw_rect_outline(tx, ty, tile_size, tile_size, 1.0, 1.0, 1.0, 0.10, 10 * scale, 1.0)
			end
		end
		local sb_h = math.max(3, math.floor(4 * scale))
		local sb_y = grid_y + grid_h + math.floor(8 * scale)
		vise.ui.draw_rect(grid_x, sb_y, inner_w, sb_h, 1.0, 1.0, 1.0, 0.10, sb_h / 2)
		local thumb_w = math.floor(inner_w * 0.5)
		local thumb_x = grid_x + math.floor((inner_w - thumb_w) * extras_scroll)
		vise.ui.draw_rect(thumb_x, sb_y, thumb_w, sb_h, 1.0, 1.0, 1.0, 0.45, sb_h / 2)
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

-- Lifecycle wiring

if not vise.ui.available() then
	vise.log("ViceWaves: overlay desativado; defina enable_overlay = true no vise.ini")
end

local last_tick_err = ""
local function log_tick_err(stage: string, err: any)
	local msg = stage .. ": " .. tostring(err)
	if msg ~= last_tick_err then
		last_tick_err = msg
		vise.log("ViceWaves [aviso recuperado] " .. msg)
	end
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
	if Guard.hud_canvas_upload then
		local ok_ui, err_ui = pcall(sync_one_ui_surface, true)
		if not ok_ui then
			log_tick_err("ui_sync_hud", err_ui)
		end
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

-- Pausa do jogo com F3 aberto (SET_TIME_SCALE 0.01; volta a 1.0 ao fechar/descarregar)
local GAME_PAUSE_SCALE = 0.01
local game_paused_by_us = false

local PAUSE_BLOCK_CONTROLS: { number } = {
	0x4CF871D0, 0x972F8D1E, 0xAC4BD4F1,
	0x07CE1E61, 0xF84FA74F, 0xB2F377E8, 0xE30CD707,
	0x9469BE68, 0xD0842EDF, 0xF78D7337, 0xCEE12B50,
	0xD9D0E1C0, 0x8FFC75D6, 0xDE794E3E, 0xDB096B85, 0x06052D11,
	0xCEFD9220, 0xFEFAB9B4, 0x63A0D258, 0x65D24C98, 0x889A626F,
	0x7DCA9C75, 0xB73BCA77, 0xF19BE385, 0xF6BB7378, 0x424BD2D2,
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
	Guard.clock = ui_pulse_time
	Guard.frame += 1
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

	if Guard.hud_canvas_upload then
		pcall(request_ui_size)
	else
		local ok_ui, err_ui = pcall(sync_one_ui_surface, false)
		if not ok_ui then
			log_tick_err("ui_sync", err_ui)
		end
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

	Guard.extras(dt)
	local ok_rn, err_rn = pcall(Wx.tick, dt)
	if not ok_rn then
		log_tick_err("rain", err_rn)
	end
end)

vise.on_unload(function(reason: string)
	-- nao deixa o clima preso em chuva se o mod descarregar
	pcall(Wx.finish, "descarregou")
	pcall(Guard.lights_back)
	for _, n in ipairs(Guard.NIGHTS) do
		pcall(Guard.blip_drop, n)
	end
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
		Guard.unbind_all_pics(g)
		for _, binding in pairs(wheel_by_slot) do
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

vise.log("ViceWaves v0.8.7 carregado! Aperte F3 (ou LB + D-Pad Cima) para abrir a grade de estacoes e podcasts.")
