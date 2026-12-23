-- Roteiros do jogo inteiro (colado depois do vicewaves.luau: enxerga as variaveis dele).
;(function()
	local n, erros = 0, 0
	local function ok(c: any, msg: string)
		n += 1
		if not c then error("FALHOU em " .. string.format("%.1f", G.t) .. "s: " .. msg, 2) end
	end
	local function anda(secs: number, passo: ((number) -> ())?, dt0: number?)
		local fim = G.t + secs
		while G.t < fim do
			local dt = dt0 or 1 / 60
			G.t += dt
			if passo ~= nil then passo(dt) end
			G.y += G.speed * dt
			if not state.paused then state.elapsed += dt end
			on_tick(dt)
			G.keys = {}
		end
	end
	local function conta(acao: string, desde: number): number
		local k = 0
		for _, e in G.cmds do if e.t >= desde and e.c.action == acao then k += 1 end end
		return k
	end
	local function duck(): any
		for i = #G.cmds, 1, -1 do if G.cmds[i].c.action == "set_duck" then return G.cmds[i].c end end
		return nil
	end
	local function sem_silencio(desde: number, porque: string)
		ok(conta("stop", desde) == 0, porque .. ": mandou parar a musica")
		for _, e in G.cmds do
			if e.t >= desde and e.c.action == "set_duck" then
				ok(e.c.auto_pause ~= true, porque .. ": pausou a musica")
				ok(e.c.factor >= 0.6, porque .. ": volume caiu para " .. tostring(e.c.factor))
			end
		end
	end

	-- O plugin conectado, a radio do mod na vaga 3 da roda, o jogador num carro.
	state.connected = true
	mod_enabled = true
	state.active_station = "04"
	state.playing = true
	state.paused = false
	wheel_setup_done = true
	wheel_by_slot[3] = { station_id = "04", stock_hash = 77 }
	G.veh, G.speed = "carro", 20.0
	anda(8)
	local d = duck()
	ok(d ~= nil and d.auto_pause == false and d.factor > 0.9 and d.acoustic_mode == 0, "a radio nao tocou no carro")

	-- 1) O defeito antigo inteiro: bate forte, e o jogo desliga o radio do carro por 40 segundos.
	for volta = 1, 6 do
		local ini = G.t
		G.speed, G.body = 32.0, 1000.0
		anda(3)
		G.speed, G.body = 4.0, 800.0
		anda(0.1)
		G.radio_on = false
		-- em metade das batidas o motor tambem apaga por uns segundos
		G.engine = volta % 2 == 1
		anda(6)
		G.engine = true
		anda(34, function(dt) G.speed = math.min(20.0, G.speed + 4 * dt) end)
		G.radio_on = true
		anda(12)
		sem_silencio(ini, "batida " .. volta)
		ok(conta("car_crash", ini) == 1, "batida " .. volta .. " chiou " .. conta("car_crash", ini) .. " vezes")
	end

	-- 2) Desligar pela roda, sem bater, continua parando a musica.
	do
		local ini = G.t
		G.radio_on = false
		anda(3)
		ok(conta("stop", ini) >= 1 or duck().auto_pause == true, "desligou pela roda e a musica continuou")
		G.radio_on = true
		state.active_station = "04"
		state.paused = false
		anda(3)
	end

	-- 3) Dirigir uma noite com quadros engasgados: nenhuma batida inventada.
	do
		local ini, alvo = G.t, 25.0
		math.randomseed(3)
		for _ = 1, 400 do
			alvo = math.random() * 50
			for _ = 1, 40 do
				local dt = if math.random() < 0.04 then 0.2 else 0.014 + math.random() * 0.01
				G.speed = math.max(0, G.speed + math.clamp(alvo - G.speed, -13 * dt, 8 * dt))
				anda(dt * 0.5, nil, dt)
			end
		end
		ok(conta("car_crash", ini) == 0, "chiou sem bater")
		sem_silencio(ini, "passeio")
	end

	-- 4) Temporal: a radio sobe um pouco, a rua esvazia aos poucos e volta.
	do
		G.speed = 15.0
		anda(5)
		local seco = duck().factor
		G.rain = 1.0
		anda(70)
		ok(duck().factor > seco * 1.05 and duck().factor < seco * 1.15, "volume na chuva: " .. duck().factor .. " de " .. seco)
		ok(G.density > 0.44 and G.density < 0.5, "pessoas na chuva: " .. G.density)
		G.rain = 0.0
		anda(60)
		local parado = G.densities
		anda(5)
		ok(G.densities == parado, "a chuva passou e a rua continua sendo esvaziada")
		ok(math.abs(duck().factor - seco) < 0.03, "o volume nao voltou")
	end

	-- 5) Missao: a chuva dela nao mexe nas pessoas.
	do
		state.mission_active = true
		G.rain = 1.0
		local a = G.densities
		anda(30)
		ok(G.densities == a, "mexeu nas pessoas durante a missao")
		state.mission_active = false
		G.rain = 0.0
		anda(60)
	end

	-- 6) [E] desliga tudo: bate e chove, e nada muda.
	do
		grid_open = true
		G.keys = { E = true }
		anda(0.1)
		ok(Guard.im.on == true and Guard.feel.tremor == false and G.store["tremor"] == false, "a primeira E so tira o tremor")
		G.keys = { E = true }
		anda(0.1)
		grid_open = false
		ok(Guard.im.on == false and G.store["imersao"] == false, "a tecla E nao desligou")
		anda(3)
		local ini, a = G.t, G.densities
		G.rain = 1.0
		G.speed = 32.0
		anda(3)
		G.speed = 3.0
		anda(40)
		ok(conta("car_crash", ini) == 0 and G.densities == a, "desligada e ainda mexeu")
		grid_open = true
		G.keys = { E = true }
		anda(0.1)
		grid_open = false
		ok(Guard.im.on == true and Guard.feel.tremor == true, "a terceira E liga tudo de novo")
		G.rain = 0.0
		anda(60)
	end

	-- 7) Cada carro com seu som, vento, lataria e raio, trocando de carro o tempo todo.
	do
		local function ult(acao: string): any
			for i = #G.cmds, 1, -1 do if G.cmds[i].c.action == acao then return G.cmds[i].c end end
			return nil
		end
		local function entra(nome: string, classe: number, maxima: number, corpo: number, kmh: number)
			G.veh, G.classe, G.maxima, G.body, G.speed = nome, classe, maxima, corpo, kmh / 3.6
			anda(4)
		end
		-- de fabrica: igual ao jogo, todo carro com o mesmo som limpo por dentro
		for _, c in ipairs({ { "fusca", 1, 30 }, { "suv", 2, 45 }, { "moto", 8, 60 } }) do
			entra(c[1], c[2], c[3], 1.0, 40)
			ok(duck().native_hpf == 0 and duck().native_lpf == 0 and duck().eq0_db == 0 and duck().reverb == 0, c[1] .. " mudou o som sem o jogador pedir")
		end
		grid_open = true
		G.keys = { V = true }
		anda(0.1)
		grid_open = false
		ok(Guard.voices == true and G.store["som_por_carro"] == true, "a tecla V nao ligou o som de cada carro")
		G.veh = nil
		anda(1)
		entra("fusca", 1, 30, 1.0, 40)
		ok(duck().native_hpf == 150 and duck().native_lpf == 7000, "carro fuleiro com som bom")
		entra("suv", 2, 45, 1.0, 40)
		ok(duck().native_hpf <= 40 and duck().eq0_hz == 62 and duck().eq0_db == 4.0, "SUV sem grave")
		entra("sedan", 1, 45, 1.0, 40)
		ok(duck().native_hpf == 40 and duck().eq0_db == 0.0, "carro comum mudou de som")
		ok(ult("car_wear") == nil or (ult("car_wear").wind == 0 and ult("car_wear").rattle == 0), "vento em carro fechado")
		entra("moto", 8, 60, 1.0, 180)
		ok(ult("car_wear") ~= nil and ult("car_wear").wind > 0.9, "moto a 180 sem vento")
		G.speed = 0.0
		anda(3)
		ok(ult("car_wear").wind == 0, "moto parada com vento")
		entra("lata velha", 1, 45, 0.2, 40)
		ok(ult("car_wear").rattle > 0.8, "carro destruido sem tremer")
		entra("sedan2", 1, 45, 1.0, 40)
		ok(ult("car_wear").rattle == 0, "carro novo herdou o tremor do outro")
		-- tempestade: estala, mas pouco; na missao, nada
		local ini = G.t
		ok(conta("radio_zap", ini) == 0, "raio com ceu limpo")
		local function chove(secs: number)
			anda(secs, function() Wx.hud_kind, Wx.hud_poll = "thunder", 9.0 end)
		end
		chove(300)
		local k = conta("radio_zap", ini)
		ok(k >= 5 and k <= 17, "raios em 5 minutos: " .. k)
		state.mission_active = true
		ini = G.t
		chove(200)
		ok(conta("radio_zap", ini) == 0, "estalou na missao")
		state.mission_active = false
		Guard.flash = true
		ini = G.t
		anda(0.1)
		ok(conta("radio_zap", ini) == 1 and Guard.flash == false, "o raio do mod nao estalou junto")
		Wx.hud_poll = 0.0
		anda(3)
		-- a pe: nada do carro continua valendo
		G.veh = nil
		anda(5)
		ok(ult("car_wear").wind == 0 and ult("car_wear").rattle == 0, "a pe com som de carro")
		-- desligada: som de sempre
		Guard.im.on, Guard.voices = false, false
		entra("fusca", 1, 30, 0.1, 200)
		ok(duck().native_hpf == 0 and ult("car_wear").rattle == 0, "desligada e ainda mexe no som do carro")
		Guard.im.on = true
		G.body = 1.0
		sem_silencio(ini, "troca de carros")
		-- pouca conversa com o jogo e com o som: cada carro e anotado uma vez
		local anot = 0
		for _, l in G.logs do if string.find(l[2], "ViceWaves carro:", 1, true) then anot += 1 end end
		ok(anot <= 14, "anotou carro demais: " .. anot)
		entra("sedan3", 1, 45, 1.0, 60)
		ini = G.t
		anda(60)
		ok(conta("car_wear", ini) == 0, "mandou vento sem precisar")
	end

	-- 8) Leveza sem perder resposta: porta aberta aparece em 0,1 s, e a lista de radios acompanha mudancas.
	do
		entra_porta, Guard.voices = 0.0, true
		N["VEHICLE::GET_VEHICLE_DOOR_ANGLE_RATIO"] = function(_, d) return if d == 5 then entra_porta else 0.0 end
		G.veh, G.speed, G.classe, G.body = "porta", 0.0, 1, 1.0
		anda(2)
		local fechado = duck().reverb
		ok(fechado > 0.02, "cabine fechada sem eco: " .. fechado)
		entra_porta = 1.0
		anda(0.1)
		ok(state.veh_openness("porta") > 0.8 and duck().reverb < 0.005, "a porta demorou a valer")
		entra_porta, Guard.voices = 0.0, false
		anda(0.1)
		ok(state.veh_openness("porta") == 0.0, "a porta fechou e o mod nao viu")
		-- cada carro tem as suas portas, mesmo perguntando de varios ao mesmo tempo
		N["VEHICLE::GET_VEHICLE_DOOR_ANGLE_RATIO"] = function(v, d) return if v == "c3" and d == 0 then 1.0 else 0.0 end
		anda(0.1)
		for volta = 1, 3 do
			for i = 1, 12 do ok((state.veh_openness("c" .. i) > 0.5) == (i == 3), "porta do carro errado: c" .. i) end
		end
		local cont, velho = 0, vise.native.call
		vise.native.call = function(...) cont += 1; return velho(...) end
		G.speed = 20.0
		anda(10)
		vise.native.call = velho
		ok(cont / 600 < 34, "perguntas ao jogo por quadro: " .. cont / 600)

		local function linha(i: number, nome: string, gen: number): string
			return `ST|0{i}|{nome}|s|radio|#ff4d94|{i}|50|8|3|1.5|{gen}|Cat{i}|0|1|0`
		end
		local cab = "A=04\nN=x\nP=1\nE=1\nD=200\nI=0\nL=50\n"
		apply_wire_state(cab .. linha(1, "Um", 1) .. "\n" .. linha(2, "Dois", 1) .. "\n" .. linha(3, "Tres", 1))
		local antes = state.stations
		apply_wire_state(cab .. linha(1, "Um", 1) .. "\n" .. linha(2, "Dois", 1) .. "\n" .. linha(3, "Tres", 1))
		ok(state.stations == antes and #antes == 3, "remontou a lista sem precisar")
		apply_wire_state(cab .. linha(1, "Um", 1) .. "\n" .. linha(2, "Dois", 2) .. "\n" .. linha(3, "Tres", 1))
		ok(state.stations[2].tile_gen == 2 and state.stations[1].name == "Um" and #state.stations == 3, "capa nova nao chegou")
		apply_wire_state(cab .. linha(1, "Um", 1) .. "\n" .. linha(3, "Tres", 1))
		ok(#state.stations == 2 and #categories == 3, "radio removida continua na lista")
		apply_wire_state(cab .. linha(3, "Tres", 1) .. "\n" .. linha(1, "Um", 1))
		ok(state.stations[1].id == "03" and state.stations[2].id == "01", "ordem trocada nao chegou")
	end

	-- 9) Grave que se sente: controle e luz do carro.
	do
		local usos: any = {}
		local luz, freio, farol = false, false, false
		local function anota(nome: string, f: ((...any) -> ())?)
			N[nome] = function(...)
				usos[nome] = (usos[nome] or 0) + 1
				if f ~= nil then f(...) end
			end
		end
		local forte = 0
		anota("PAD::SET_CONTROL_SHAKE", function(pad, ms, forca)
			ok(pad == 0 and ms >= 40 and ms <= 120 and forca >= 15 and forca <= 125, "tremor fora do limite")
			forte = forca
		end)
		anota("VEHICLE::SET_VEHICLE_INTERIORLIGHT", function(v, on) ok(v == "porta", "luz de outro carro"); luz = on end)
		anota("VEHICLE::SET_VEHICLE_BRAKE_LIGHTS", function(v, on) ok(v == "porta", "freio de outro carro"); freio = on end)
		anota("VEHICLE::_SET_VEHICLE_LIGHTS_FORCED_OFF", function(v, on) ok(v == "porta", "farol de outro carro"); farol = on end)
		local mala = 0.0
		N["VEHICLE::GET_VEHICLE_DOOR_ANGLE_RATIO"] = function(_, d) return if d == 5 then mala else 0.0 end
		N["ENTITY::GET_OFFSET_FROM_ENTITY_GIVEN_WORLD_COORDS"] = function() return 0.0, -4.0, 0.0 end
		G.veh, G.speed, G.wanted, G.sem_fone = "porta", 5.0, 0, true
		state.volume = 1.0
		N["AUDIO::_GET_ENTITY_RADIO_STATION"] = function() return 77 end
		wheel_by_hash[77] = wheel_by_slot[3]
		wheel_by_slot[3].station_id = "04"
		state.active_station, state.paused, state.playing = "04", false, true
		anda(4)
		-- cada pancada do plugin, num ritmo qualquer
		local prox, periodo, forca = 0.0, 0.5, 0.7
		local acesas, antes = 0, false
		local function festa(secs: number)
			anda(secs, function(dt)
				prox -= dt
				if prox <= 0.0 then
					prox += periodo
					if Guard.feel.on then EV["vicewaves:kick"]({ n = 1, s = forca }) end
				end
				if luz and not antes then acesas += 1 end
				antes = luz
			end)
		end
		local function zera() table.clear(usos); acesas = 0 end
		-- dirigindo: nada, mesmo com o porta-malas aberto
		PAD.on, PAD.x, mala = true, 1.0, 1.0
		zera(); festa(5)
		ok(next(usos) == nil and not Guard.feel.on, "mexeu dirigindo")
		-- desceu do carro parado, porta-malas fechado: nada
		mala, G.speed, G.veh = 0.0, 0.0, nil
		zera(); festa(5)
		ok(Guard.feel.src == "car", "nao achou o som do carro da rua")
		ok(next(usos) == nil and not Guard.feel.on, "mexeu com o porta-malas fechado")
		-- abriu: controle e luz juntos com a batida
		mala = 1.0
		zera(); festa(10)
		ok(Guard.feel.on and conta("feel", G.t - 11) == 1, "nao ligou a escuta do grave uma vez so")
		ok((usos["PAD::SET_CONTROL_SHAKE"] or 0) >= 17, "controle nao tremeu: " .. tostring(usos["PAD::SET_CONTROL_SHAKE"]))
		ok(acesas >= 9 and acesas <= 21, "piscadas em 10 s: " .. acesas)
		ok(farol == false or Guard.feel.lit ~= nil, "farol preso")
		-- som fraco treme menos
		local perto = forte
		forca = 0.2; festa(3)
		ok(forte < perto, "de longe tremeu igual")
		forca = 0.7
		-- musica muito rapida: nunca mais de 2 piscadas por segundo
		periodo = 0.19
		zera(); festa(20)
		ok(acesas <= 41, "piscou rapido demais: " .. acesas)
		periodo = 0.5
		-- de dia os farois ficam em paz
		Wx.hud_hour, Wx.hud_poll = 12, 9.0
		zera(); anda(1); festa(5)
		ok(farol == false, "mexeu no farol de dia")
		-- teclado: a luz pisca, o controle nao
		PAD.x = 0.0
		anda(130)
		zera(); festa(5)
		ok(usos["PAD::SET_CONTROL_SHAKE"] == nil and acesas > 3, "tremeu o controle largado na mesa")
		PAD.x = 1.0
		anda(1)
		-- mira, tiro e policia: a vibracao e do jogo
		for _, q in ipairs({ "PED::IS_PED_SHOOTING", "PED::IS_PED_IN_MELEE_COMBAT", "PLAYER::IS_PLAYER_FREE_AIMING" }) do
			N[q] = function() return true end
			zera(); festa(3)
			ok(usos["PAD::SET_CONTROL_SHAKE"] == nil, "tremeu com " .. q)
			N[q] = nil
		end
		G.wanted = 2
		zera(); festa(3)
		ok(usos["PAD::SET_CONTROL_SHAKE"] == nil, "tremeu com a policia atras")
		G.wanted = 0
		-- tudo que interrompe devolve as luzes na hora
		for nome, liga in pairs({
			missao = function(v) state.mission_active = v end,
			conversa = function(v) dialogue_active = v end,
			pausou = function(v) state.paused = v end,
			fechou = function(v) mala = if v then 0.0 else 1.0 end,
			saiu = function(v) G.speed = if v then 5.0 else 0.0 end,
		}) do
			festa(2)
			ok(Guard.feel.on, nome .. ": a festa nao voltou")
			if nome ~= "conversa" then
				liga(true); anda(0.3); zera(); festa(2)
				ok(not luz and not freio and not farol and Guard.feel.lit == nil, nome .. ": luz presa")
				ok(next(usos) == nil, nome .. ": continuou mexendo")
				liga(false)
			end
			anda(1)
		end
		-- so o tremor desligado
		Guard.feel.tremor = false
		zera(); festa(4)
		ok(usos["PAD::SET_CONTROL_SHAKE"] == nil and acesas > 2, "a opcao sem tremor nao valeu")
		Guard.feel.tremor = true
		-- evento estranho nao derruba nada
		for _, m in ipairs({ 1, "x", {}, { s = "a" }, { s = 0 / 0 } }) do EV["vicewaves:kick"](m); anda(0.05) end
		-- descarregar no meio da piscada devolve o farol
		Wx.hud_hour, Wx.hud_poll = 23, 9.0
		anda(1)
		EV["vicewaves:kick"]({ s = 0.9 }); anda(0.03)
		ok(Guard.feel.lit == "porta" and farol == true and luz == true, "nao acendeu")
		Guard.lights_back()
		ok(farol == false and luz == false and freio == false, "descarregou com o farol apagado")
		G.veh = "porta"
		PAD.on = false
		Wx.hud_poll = 0.0
		anda(3)
	end

	-- 10) Boletim do tempo: cada fala uma vez, na hora certa e so do que vai acontecer mesmo.
	do
		local function dia(kind: string, shift: number, de: number, ate: number): any
			local falou, told = {}, {}
			local h = de
			while h < ate do
				local t, secs = Wx.talk_pick(kind, shift, h, told)
				if t ~= nil then
					ok(secs > 0 and secs < 1000, kind .. ": prazo " .. secs)
					table.insert(falou, { t, h, secs })
					if string.sub(t, 1, 6) == "manha_" then told.manha = true else
						for i, e in ipairs(Wx.TALK[kind]) do if e[2] == t then told[i] = true end end
					end
				end
				h += 1 / 120
			end
			return falou
		end
		for _, kind in ipairs(Wx.DAY_IDS) do
			-- as horas do boletim existem no roteiro do dia
			for _, e in ipairs(Wx.TALK[kind] or {}) do
				local achou = false
				for _, s in ipairs(Wx.DAYS[kind]) do achou = achou or s[1] == e[1] end
				ok(achou, kind .. ": hora " .. e[1] .. " nao esta no roteiro")
			end
			for shift = -0.7, 0.9, 0.1 do
				local falou = dia(kind, shift, 5.0, 29.0)
				ok(#falou == 1 + #(Wx.TALK[kind] or {}), kind .. ": falou " .. #falou .. " vezes")
				ok(falou[1][1] == "manha_" .. kind, kind .. ": a primeira fala nao foi a da manha")
				Wx.diary = { kind = kind, shift = shift, last = "", last2 = "", dry_days = 0, calm_days = 0, dry = 0.0 }
				for i, f in ipairs(falou) do
					local fim = f[2] + f[3] / Wx.GAME_HOUR
					local function seco(h: number): boolean
						G_h = Wx.day_hour
						Wx.day_hour = function() return h end
						local g = Wx.script_goal(0.0)
						Wx.day_hour = G_h
						return not Wx.WET[g]
					end
					if f[1] == "perto_chuva" or f[1] == "perto_temporal" then
						ok(seco(f[2]) and seco(fim), kind .. ": avisou de chuva ja chovendo")
						ok(not seco(fim + 0.5), kind .. ": avisou e nao choveu")
					end
					if i > 1 then ok(f[2] - falou[i - 1][2] > 0.9, kind .. ": duas falas coladas") end
				end
			end
		end
		-- no jogo: liga, fala, nao repete, nem depois de fechar e abrir
		G.speed = 20.0
		state.active_station, state.playing, state.paused, state.active_mode = "04", true, false, "radio"
		Wx.diary = { kind = "noite_de_chuva", shift = 0.0, last = "", last2 = "", dry_days = 0, calm_days = 0, dry = 0.0 }
		Wx.told, Wx.boost, Wx.active, Wx.spell, Wx.manual_preset, Wx.cur_preset = nil, true, true, nil, "", "clear"
		G.store["wx_told"] = nil
		local function as(h: number, secs: number): number
			local ini = G.t
			anda(secs, function()
				Wx.hud_hour, Wx.hud_min, Wx.hud_poll = h // 1, (h % 1) * 60, 9.0
				Wx.last_clock_mins, Wx.last_dh = -1, nil
				Wx.active, Wx.boost, Wx.spell = true, true, Wx.spell
			end)
			return conta("weather_talk", ini)
		end
		state.mission_active = true
		ok(as(8, 5) == 0, "boletim na missao")
		state.mission_active = false
		Wx.active = true
		ok(as(8, 10) == 1, "nao falou de manha")
		ok(as(10, 5) == 0, "repetiu de manha")
		Wx.told = nil
		ok(as(10, 5) == 0, "abriu o jogo de novo e repetiu")
		ok(as(15, 5) == 0, "falou fora de hora")
		ok(as(19, 10) == 1, "nao avisou da chuva")
		Wx.told = nil
		ok(as(19.2, 5) == 0, "avisou da chuva duas vezes")
		Wx.diary.kind = "praia"
		Guard.im.on = false
		ok(as(8, 5) == 0, "boletim com a imersao desligada")
		Guard.im.on = true
		state.active_mode = "podcast"
		ok(as(8, 5) == 0, "boletim no podcast")
		state.active_mode = "radio"
		Wx.hud_poll = 0.0
	end

	-- 11) Agenda da balada: uma semana inteira.
	do
		local icones, criados, tirados, nomes = {}, 0, 0, 0
		N["MAP::BLIP_ADD_FOR_COORDS"] = function(estilo, x) criados += 1; icones[criados] = x; ok(estilo == 0xDCE5CDF5, "icone errado"); return criados end
		-- o jogo so deixa tirar de vez em quando (turno do script certo)
		local turno = 0
		N["MAP::REMOVE_BLIP"] = function(b)
			turno += 1
			if turno % 7 == 0 then icones[buffer.readi32(b, 0)] = nil; tirados += 1; buffer.writei32(b, 0, 0) end
		end
		N["MAP::_BLIP_SET_TEXT_BY_HASH"] = function() nomes += 1 end
		local dow = 1
		N["CLOCK::GET_CLOCK_DAY_OF_WEEK"] = function() return dow end
		state.stations = {}
		for _, id in ipairs({ "01_CDR_2000", "02_Rewind_80_90", "04_Afterhours", "06_Baile_da_Rua", "09_Balada_VIP", "10_Forro_e_Sertanejo", "13_Anime", "14_Leonida_305", "15_Forro" }) do
			table.insert(state.stations, { id = id, is_live = false, track_count = 5, name = id, club = id == "09_Balada_VIP" })
		end
		local nine = { x = -676.77, y = 499.45, z = 2.86, station_id = "09_Balada_VIP", rotation = {}, schedule = {
			{ days = { "sab" }, start_hour = 23, end_hour = 24, station_id = "13_Anime" },
			{ days = { "dom" }, start_hour = 0, end_hour = 1, station_id = "13_Anime" },
			{ start_hour = 22, end_hour = 2, station_id = "09_Balada_VIP" }, { start_hour = 2, end_hour = 22, station_id = "04_Afterhours" },
		} }
		local luv = { x = 2010.8, y = 1169.4, z = 2.1, station_id = "04_Afterhours", rotation = {}, schedule = {} }
		local ini = G.t
		local function hora(d: number, h: number)
			dow, G.hour = d, h
			anda(4.2)
		end
		local maximo = 0
		for d = 1, 7 do
			for h = (if d == 1 then 2 else 0), 23 do
				hora(d % 7, h)
				local vivos = 0
				for _ in pairs(icones) do vivos += 1 end
				maximo = math.max(maximo, vivos)
				local q = resolve_club_station_id(nine :: any, "a")
				local l = resolve_club_station_id(luv :: any, "b")
				local esperado = if h >= 2 and h < 22 then "04_Afterhours" else "09_Balada_VIP"
				if (d == 5 and h >= 22) or (d == 6 and h < 4) then esperado = "06_Baile_da_Rua" end
				if (d == 6 and h == 23) or (d == 7 and h == 0) then esperado = "13_Anime" end
				ok(q == esperado, string.format("dia %d %dh na nine: %s em vez de %s", d, h, q, esperado))
				local latina = (d == 4 and h >= 21) or (d == 5 and h < 3)
				local anos2000 = d == 7 and h >= 20
				ok(l == (if latina then "14_Leonida_305" elseif anos2000 then "01_CDR_2000" else "04_Afterhours"), string.format("dia %d %dh na luv: %s", d, h, l))
			end
		end
		hora(1, 12)
		ok(criados == 6 and nomes == 6 and tirados == 6 and next(icones) == nil, string.format("icones: %d criados, %d tirados", criados, tirados))
		ok(maximo <= 2, "icones demais no mapa: " .. maximo)
		local avisos = 0
		for _, e in G.cmds do if e.t >= ini and e.c.action == "show_toast" then avisos += 1 end end
		ok(avisos == 6, "avisos na semana: " .. avisos)
		-- missao tira o icone; depois ele volta; sem a radio do tema nao promete nada
		hora(5, 23)
		ok(next(icones) ~= nil, "sexta sem icone")
		state.mission_active = true
		anda(3)
		ok(next(icones) == nil, "icone durante a missao")
		state.mission_active = false
		anda(3)
		ok(next(icones) ~= nil, "o icone nao voltou")
		hora(1, 12)
		for i, st in ipairs(state.stations) do if st.id == "06_Baile_da_Rua" then st.track_count = 0 end end
		hora(5, 23)
		ok(next(icones) == nil and resolve_club_station_id(nine :: any, "a") == "09_Balada_VIP", "prometeu funk sem ter a radio")
		-- desligada: tudo como antes
		for i, st in ipairs(state.stations) do st.track_count = 5 end
		Guard.im.on = false
		anda(2)
		ok(next(icones) == nil and resolve_club_station_id(nine :: any, "a") == "09_Balada_VIP", "agenda com a imersao desligada")
		Guard.im.on = true
		hora(1, 12)
	end

	-- 13) Carros ouvidos da rua com os numeros do proprio jogo (evento `vicewaves:cars`).
	do
		local function perto(a: number, b: number, folga: number) return math.abs(a - b) <= folga end
		-- a curva: referencia calculada direto das constantes do executavel
		for _, r in ipairs({ { 0, 0 }, { 5, 0 }, { 10, -5.5414 }, { 20, -16.5528 }, { 30, -25.0654 }, { 55, -42.8073 }, { 100, -48.0 } }) do
			local db = 20 * math.log10(Guard.game_gain(r[1], 1.0))
			ok(perto(db, r[2], 0.01), string.format("a %d m deu %.3f dB em vez de %.3f", r[1], db, r[2]))
		end
		ok(Guard.game_gain(15, 2.0) == Guard.game_gain(10, 1.0) and Guard.game_gain(10, 0.5) == Guard.game_gain(20, 1.0), "escala de alcance")
		local antes = 2.0
		for i = 0, 700 do
			local g = Guard.game_gain(i / 10, 1.0)
			ok(g <= antes and g > 0, "a curva subiu em " .. i / 10)
			antes = g
		end
		local coords, est = N["ENTITY::GET_ENTITY_COORDS"], N["AUDIO::_GET_ENTITY_RADIO_STATION"]
		local cx, cy = G.x + 3, G.y
		N["ENTITY::GET_ENTITY_COORDS"] = function(h) if h == "ped" then return G.x, G.y, G.z end return cx, cy, G.z end
		N["AUDIO::_GET_ENTITY_RADIO_STATION"] = function() return 77 end
		wheel_by_hash[77] = { station_id = "04", stock_hash = 77 } :: any
		local function linha(x: number, y: number, hash: number, on: number, aberto: number, db: number, lpf: number, id: string): string
			return string.format("%.2f|%.2f|%.2f|%d|%d|%.3f|%.2f|%d|0.71|%d|0.71|90|6.0|1.00|0|0.0|1.00|1.000|%s", x, y, G.z, hash, on, aberto, db, lpf, 0, id)
		end
		local carros = ""
		local vez = 0.0
		local function rua(secs: number)
			anda(secs, function(dt)
				vez -= dt
				if vez <= 0 then
					vez = 0.1
					EV["vicewaves:cars"]({ c = carros })
				end
			end)
		end
		local function ult(acao: string): any
			for i = #G.cmds, 1, -1 do if G.cmds[i].c.action == acao then return G.cmds[i].c end end
			return nil
		end
		G.veh, G.speed, G.sem_fone, G.radio_on = "meu", 0.0, true, true
		state.active_station, state.playing, state.paused = "04", true, false
		anda(3)
		local ini = G.t
		G.veh = nil
		carros = linha(cx, cy, 77, 1, 0.0, -9.0, 400, "aa")
		rua(4)
		-- o som do carro dele, por fora, foi aprovado no jogo: os numeros do jogo nao entram nele sozinhos
		ok(duck().acoustic_mode == 0 and duck().auto_pause == false and duck().factor > 0.1, "mexeu no som aprovado do carro do jogador")
		Guard.own_game = true
		ini = G.t
		rua(4)
		ok(conta("car_ears", ini) >= 6 and conta("car_ears", ini) <= 10, "posicao do jogador: " .. conta("car_ears", ini))
		local f = duck()
		ok(f.acoustic_mode == 6 and f.native_lpf == 400 and f.eq0_hz == 90 and f.eq0_db == 6 and f.native_lq == 0.71, "o carro fechado nao usou os cortes do jogo: modo " .. f.acoustic_mode)
		local esp = 0.7 * 10 ^ (-9 / 20)
		ok(perto(f.factor, esp, 0.04), "volume do carro fechado: " .. f.factor .. " esperado " .. esp)
		carros = linha(cx, cy, 77, 1, 1.0, 0.0, 0, "aa")
		rua(3)
		ok(duck().native_lpf == 0 and duck().factor > f.factor * 2, "abrir o carro nao soltou o som")
		-- 30 metros: a mesma queda do jogo
		G.x -= 27
		rua(3)
		local d30 = math.sqrt((3 + 27) ^ 2 + (4 * 0.35) ^ 2)
		ok(perto(duck().factor, 0.7 * Guard.game_gain(d30, 1.0), 0.02), "a 30 m: " .. duck().factor)
		G.x += 27
		-- sem os dados do jogo volta o jeito antigo, sem cortar a musica
		rua(1)
		anda(3)
		ok(duck().acoustic_mode == 0 and duck().auto_pause == false, "sem os dados do jogo o carro emudeceu")
		-- vizinhos: so carro ligado e na nossa vaga; o meu nunca conta como vizinho
		G.radio_on = false
		rua(3)
		ini = G.t
		carros = linha(cx, cy, 77, 1, 0, -9, 400, "aa") .. ";" .. linha(G.x + 9, G.y, 5, 1, 0, -6, 500, "bb") .. ";" .. linha(G.x + 12, G.y, 77, 0, 0, -6, 500, "cc")
		last_radio_veh = "meu"
		G.radio_on = true
		rua(3)
		ok(conta("neighbor_play", ini) == 0, "tocou carro desligado, original ou o seu")
		carros ..= ";" .. linha(G.x + 14, G.y, 77, 1, 0.4, -6, 900, "dd")
		rua(2)
		local v = ult("neighbor_spatial")
		ok(ult("neighbor_play") ~= nil and ult("neighbor_play").key == "dd" and v.mode == 6 and v.lpf == 900 and v.eq[1] == 90, "vizinho nao veio do jogo")
		ok(v.gain > 0.05 and v.gain < 0.35, "volume do vizinho: " .. v.gain)
		-- outro um pouco mais perto nao rouba a vez; bem mais perto, sim
		carros ..= ";" .. linha(G.x + 12.5, G.y, 77, 1, 0.4, -6, 900, "ee")
		rua(2)
		ok(ult("neighbor_play").key == "dd", "pulou de carro a toa")
		carros ..= ";" .. linha(G.x + 5, G.y + 3, 77, 1, 0.4, -6, 900, "ff")
		ini = G.t
		rua(3)
		ok(ult("neighbor_play").key == "ff" and conta("neighbor_stop", ini) == 1 and conta("neighbor_play", ini) == 1, "nao trocou para o carro mais perto")
		carros = ""
		ini = G.t
		rua(2)
		ok(conta("neighbor_stop", ini) == 1, "os carros foram embora e o som ficou")
		for _, lixo in ipairs({ "x", "1|2|3", ";;;", string.rep("nan|", 18) .. "z", "" }) do
			EV["vicewaves:cars"]({ c = lixo })
			anda(0.2)
		end
		EV["vicewaves:cars"]("lixo")
		anda(0.5)
		-- caixa F10: sem limite brusco e com o corte da caixinha do jogo
		last_radio_veh = nil
		G.veh = nil
		portable_emitter = { x = G.x + 4, y = G.y, z = G.z, interior_id = 0, from_native_selector = false } :: any
		anda(2)
		ok(duck().acoustic_mode == 2 and duck().native_lpf == 0, "a F10 mudou sem ter visto a caixinha")
		Guard.box_seen({ 4200, 180, 900, 3, 1, 0, 0, 1 })
		anda(2)
		ok(duck().native_lpf == 4200 and duck().native_hpf == 180 and duck().eq0_db == 3 and #G.store["caixinha"] == 8, "a F10 nao soa como a caixinha")
		ok(duck().factor > 0.78, "F10 baixa de perto: " .. duck().factor)
		portable_emitter = nil
		-- Pegar um carro que vinha tocando: continua na mesma radio. Cada carro com a sua.
		Guard.own_game = false
		local velho77, velho78 = wheel_by_slot[3], wheel_by_slot[4]
		wheel_by_slot[3] = { station_id = "04", stock_hash = 77 } :: any
		wheel_by_slot[4] = { station_id = "06", stock_hash = 78 } :: any
		wheel_by_slot[5] = { station_id = "10", stock_hash = 79 } :: any
		for i = 3, 5 do wheel_by_hash[74 + i] = wheel_by_slot[i] end
		local no_jogo = { npc1 = 77, npc2 = 77, npc3 = 79 }
		local onde = { npc1 = { 3, 0 }, npc2 = { 40, 0 }, npc3 = { 80, 0 } }
		local ox, oy = G.x, G.y
		N["ENTITY::GET_ENTITY_COORDS"] = function(h)
			if onde[h] then return ox + onde[h][1], oy + onde[h][2], G.z end
			return G.x, G.y, G.z
		end
		N["AUDIO::_GET_ENTITY_RADIO_STATION"] = function(h) return no_jogo[h] or 0 end
		local aceita, trocas = true, 0
		N["AUDIO::_CHANGE_ENTITY_RADIO_STATION"] = function(h, hash)
			trocas += 1
			if aceita then no_jogo[h] = hash end
			return aceita
		end
		G.idx, G.radio_on, G.sem_fone = 255, true, true
		local tocando = {} -- o que o plugin escolheu para cada carro da rua
		local escolha = { a1 = "06", a2 = "10", a3 = "10" }
		local function cidade(secs: number)
			anda(secs, function(dt)
				vez -= dt
				if vez <= 0 then
					vez = 0.1
					local t = {}
					for h, id in pairs({ npc1 = "a1", npc2 = "a2", npc3 = "a3" }) do
						table.insert(t, linha(ox + onde[h][1], oy + onde[h][2], no_jogo[h], 1, 0, -6, 500, id))
					end
					local np = ult("neighbor_play")
					local k = if np ~= nil and escolha[np.key] then np.key else ""
					if k ~= "" and tocando[k] == nil then tocando[k] = np.station or escolha[k] end
					EV["vicewaves:cars"]({ c = table.concat(t, ";"), k = k, s = tocando[k] or "" })
				end
			end)
		end
		local function perto_de(h: string) G.x, G.y = ox + onde[h][1] - 3, oy end
		local function sel(): any local c = ult("select") return c and c.station end
		local function pega(h: string)
			state.active_station, state.paused = nil, false
			G.x, G.y = ox + onde[h][1], oy
			G.veh = h
			cidade(2)
			state.active_station = sel()
			cidade(1)
		end
		for volta = 1, 2 do
			aceita = volta == 1 -- na segunda volta o jogo recusa trocar a estacao
			trocas, tocando, Guard.heard, Guard.keep = 0, {}, {}, {}
			no_jogo.npc1, no_jogo.npc2, no_jogo.npc3 = 77, 77, 79
			G.veh, last_radio_veh, state.active_station = nil, nil, nil
			perto_de("npc1")
			cidade(3)
			ok(tocando.a1 == "06", "o carro 1 nao tocou na rua")
			pega("npc1")
			ok(sel() == "06" and trocas == 1, "volta " .. volta .. ": ouvi 06 na rua, entrei e tocou " .. tostring(sel()))
			-- sai: continua a mesma, abafada; volta: a mesma
			G.veh = nil
			G.x -= 3
			cidade(3)
			ok(duck().acoustic_mode == 0 and sel() == "06" and duck().auto_pause == false, "volta " .. volta .. ": sai do carro e a radio mudou para " .. tostring(sel()))
			G.veh = "npc1"
			cidade(2)
			ok(sel() == "06", "voltei para o mesmo carro e trocou")
			-- outro carro: a radio DELE, nunca a do primeiro
			G.veh, state.active_station = nil, nil
			perto_de("npc2")
			last_radio_veh = nil
			cidade(4)
			pega("npc2")
			ok(sel() == "10", "volta " .. volta .. ": o carro 2 era 10 e tocou " .. tostring(sel()))
			-- de volta ao primeiro, que ficou ligado: na rua ja e a radio que ele tinha
			G.veh, state.active_station = nil, nil
			perto_de("npc1")
			last_radio_veh = nil
			local ini1 = G.t
			cidade(4)
			local np = ult("neighbor_play")
			ok(conta("neighbor_play", ini1) >= 1 and np.key == "a1" and np.station == "06", "volta " .. volta .. ": o carro que eu larguei virou " .. tostring(np and np.station))
			pega("npc1")
			ok(sel() == "06", "voltei ao carro 1 e tocou " .. tostring(sel()))
			-- a roda continua mandando
			no_jogo.npc1 = 79
			cidade(1)
			ok(sel() == "10", "girei a roda e nao trocou: " .. tostring(sel()))
			state.active_station = "10"
			-- carro que nunca foi ouvido: a radio do jogo, sem mexer
			local antes_t = trocas
			G.veh, state.active_station = nil, nil
			Guard.heard["a3"] = nil
			pega("npc3")
			ok(sel() == "10" and trocas == antes_t, "mexeu na radio de um carro que ninguem ouviu")
		end
		-- em missao nao troca a estacao do carro
		G.veh, last_radio_veh, state.active_station = nil, nil, nil
		no_jogo.npc1, Guard.keep = 77, {}
		Guard.heard["a1"] = { "06", 77 }
		state.mission_active = true
		trocas = 0
		pega("npc1")
		ok(trocas == 0 and sel() == "04", "mexeu no radio do carro em missao")
		state.mission_active = false
		G.x, G.y, G.idx = ox, oy, 3
		wheel_by_slot[3], wheel_by_slot[4], wheel_by_slot[5] = velho77, velho78, nil
		wheel_by_hash[78], wheel_by_hash[79] = nil, nil
		N["AUDIO::_CHANGE_ENTITY_RADIO_STATION"] = nil
		N["ENTITY::GET_ENTITY_COORDS"], N["AUDIO::_GET_ENTITY_RADIO_STATION"] = coords, est
		wheel_by_hash[77] = nil
		G.sem_fone, G.radio_on = nil, true
		Guard.cars_live = false
		state.active_station, state.playing, state.paused = "04", true, false
	end

	-- 12) Peso: com tudo ligado, dirigindo e na rua.
	do
		G.veh, G.speed = "porta", 20.0
		anda(3)
		local cont, velho = 0, vise.native.call
		vise.native.call = function(...) cont += 1; return velho(...) end
		anda(10)
		vise.native.call = velho
		ok(cont / 600 < 34, "perguntas ao jogo por quadro: " .. cont / 600)
	end

	for _, l in G.logs do
		if string.find(l[2], "aviso recuperado", 1, true) then
			erros += 1
			if erros <= 5 then print("  erro interno:", l[2]) end
		end
	end
	ok(erros == 0, erros .. " erros internos no log")
	print(string.format("jogo inteiro: %d conferencias em %.0f min de jogo, %d comandos, tudo certo", n, G.t / 60, #G.cmds))
end)()
