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
		Guard.im.on = true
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
		entra("fusca", 1, 30, 1.0, 40)
		ok(duck().native_hpf == 150 and duck().native_lpf == 7000, "carro fuleiro com som bom")
		entra("suv", 2, 45, 1.0, 40)
		ok(duck().native_hpf == 0 and duck().eq0_hz == 62 and duck().eq0_db == 4.0, "SUV sem grave")
		entra("sedan", 1, 45, 1.0, 40)
		ok(duck().native_hpf == 0 and duck().eq0_db == 0.0, "carro comum mudou de som")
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
		Guard.im.on = false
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
		entra_porta = 0.0
		N["VEHICLE::GET_VEHICLE_DOOR_ANGLE_RATIO"] = function(_, d) return if d == 5 then entra_porta else 0.0 end
		G.veh, G.speed, G.classe, G.body = "porta", 0.0, 1, 1.0
		anda(2)
		local fechado = duck().reverb
		ok(fechado > 0.02, "cabine fechada sem eco: " .. fechado)
		entra_porta = 1.0
		anda(0.1)
		ok(state.veh_openness("porta") > 0.8 and duck().reverb < 0.005, "a porta demorou a valer")
		entra_porta = 0.0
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

	for _, l in G.logs do
		if string.find(l[2], "aviso recuperado", 1, true) then
			erros += 1
			if erros <= 5 then print("  erro interno:", l[2]) end
		end
	end
	ok(erros == 0, erros .. " erros internos no log")
	print(string.format("jogo inteiro: %d conferencias em %.0f min de jogo, %d comandos, tudo certo", n, G.t / 60, #G.cmds))
end)()
