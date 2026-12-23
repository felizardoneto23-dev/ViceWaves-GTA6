-- (tudo global de proposito: o mod ja usa quase os 200 locais que o Luau permite)
-- Um jogo de mentira: responde a tudo que o vicewaves.luau pergunta. O roteiro muda `G`.
G = {
	t = 0.0, veh = nil, speed = 0.0, x = 0.0, y = 0.0, z = 10.0, interior = 0, rain = 0.0, hour = 21, wanted = 0,
	radio_on = true, idx = 3, body = 1000.0, engine = true, dead = false, cutscene = false, water = false,
	densities = 0, density = 1.0, cmds = {}, logs = {}, store = {}, keys = {}, unknown = {},
}
ZERO = { b = false, i32 = 0, u32 = 0, f32 = 0.0, u64 = "0x0", h = "", v3 = 0.0 }
N = {
	["PLAYER::GET_PLAYER_PED"] = function() return "ped" end,
	["ENTITY::GET_ENTITY_COORDS"] = function(h) return G.x, G.y, G.z end,
	["ENTITY::GET_ENTITY_SPEED"] = function() return G.speed end,
	["ENTITY::GET_ENTITY_MODEL"] = function() return "0x00000000000000AA" end,
	["ENTITY::DOES_ENTITY_EXIST"] = function() return true end,
	["INTERIOR::GET_INTERIOR_FROM_ENTITY"] = function() return G.interior end,
	["INTERIOR::IS_COLLISION_MARKED_OUTSIDE"] = function() return true end,
	["MISC::GET_FRAME_TIME"] = function() return 0.016 end,
	["MISC::GET_GAME_TIMER"] = function() return G.t * 1000 // 1 end,
	["MISC::GET_RAIN_LEVEL"] = function() return G.rain end,
	["MISC::_GET_SCRIPT_TIME_SCALE"] = function() return 1.0 end,
	["CLOCK::GET_CLOCK_HOURS"] = function() return G.hour end,
	["PLAYER::GET_PLAYER_WANTED_LEVEL"] = function() return G.wanted end,
	["VEHICLE::GET_VEHICLE_BODY_HEALTH"] = function() return G.body end,
	["VEHICLE::GET_VEHICLE_CLASS"] = function() return G.classe or 1 end,
	["VEHICLE::GET_VEHICLE_ESTIMATED_MAX_SPEED"] = function() return G.maxima or 45.0 end,
	["VEHICLE::IS_VEHICLE_ON_ALL_WHEELS"] = function() return true end,
	["VEHICLE::ARE_ALL_VEHICLE_WINDOWS_INTACT"] = function() return true end,
	["AUDIO::GET_PLAYER_RADIO_STATION_INDEX"] = function() return if G.radio_on then G.idx else 255 end,
	["AUDIO::_GET_LOCAL_PLAYER_RADIO_IS_ON"] = function() return G.radio_on and not (G.sem_fone and G.veh == nil) end,
	["AUDIO::_GET_ENTITY_RADIO_IS_ON"] = function() return G.radio_on end,
	["AUDIO::GET_NUM_UNLOCKED_RADIO_STATIONS"] = function() return 17 end,
	["CAMERA::IS_GAMEPLAY_CAM_RENDERING"] = function() return true end,
	["CAMERA::GET_GAMEPLAY_CAM_COORD"] = function() return G.x, G.y - 4, G.z + 1 end,
	["CAMERA::GET_GAMEPLAY_CAM_ROT"] = function() return 0, 0, 0 end,
	["ANIMSCENE::_IS_CUTSCENE_PLAYING"] = function() return G.cutscene end,
	["PED::IS_PED_DEAD_OR_DYING"] = function() return G.dead end,
	["PED::IS_PED_SWIMMING_UNDER_WATER"] = function() return G.water end,
	["PED::_SET_WANDERING_PED_DENSITY_MULTIPLIER_THIS_FRAME"] = function(v)
		G.densities += 1
		G.density = v
	end,
	["MISC::GET_CURR_WEATHER_STATE"] = function(a, b, c)
		buffer.writeu32(a, 0, 1); buffer.writeu32(b, 0, 1); buffer.writef32(c, 0, 0)
	end,
}
nada = function(...) return nil end
function solto(): any
	return setmetatable({}, { __index = function() return nada end })
end
on_tick, on_unload = nil, nil
EV = {} -- quem escuta cada evento
PAD = { on = false, x = 0.0 }
vise = {
	log = function(s) table.insert(G.logs, { G.t, s }) end,
	joaat = function(s)
		local h = 0
		for i = 1, #s do h = bit32.bxor(bit32.lrotate(h, 5), string.byte(s, i)) end
		return h
	end,
	storage = { get = function(k) return G.store[k] end, set = function(k, v) G.store[k] = v end },
	on_tick = function(f) on_tick = f end, on_unload = function(f) on_unload = f end,
	events = { emit = function(_, c) table.insert(G.cmds, { t = G.t, c = c }) end, on = function(n, f) EV[n] = f end },
	input = {
		just_pressed = function(k) return G.keys[k] == true end, is_down = function() return false end,
		pad_connected = function() return PAD.on end, pad_axis = function() return PAD.x end, pad_just_pressed = function() return false end, pad_is_down = function() return false end,
	},
	memory = solto(), ui = solto(), ini = solto(), mm = solto(),
	native = {
		available = function() return true end,
		handle_valid = function(h) return type(h) == "string" and h ~= "" end,
		call = function(name, sig, ...)
			local f = N[name]
			if f ~= nil then return f(...) end
			local ret = string.match(sig, "%->(%w*)$")
			G.unknown[name] = (G.unknown[name] or 0) + 1
			if ret == "v3" then return 0.0, 0.0, 0.0 end
			return ZERO[ret or ""]
		end,
	},
}
vise.gameui = { radio = solto() }
FAKE_VH = setmetatable({ current_vehicle = function() return G.veh end, is_engine_running = function() return G.engine end },
	{ __index = function() return nada end })
