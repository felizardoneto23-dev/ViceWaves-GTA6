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

	for _, l in G.logs do
		if string.find(l[2], "aviso recuperado", 1, true) then
			erros += 1
			if erros <= 5 then print("  erro interno:", l[2]) end
		end
	end
	ok(erros == 0, erros .. " erros internos no log")
	print(string.format("jogo inteiro: %d conferencias em %.0f min de jogo, %d comandos, tudo certo", n, G.t / 60, #G.cmds))
end)()
