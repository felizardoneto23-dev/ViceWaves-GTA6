local function novo(): any
	local im = table.clone(Guard.im)
	im.on = true
	return im
end
local n = 0
local function ok(c: any, msg: string)
	n += 1
	if not c then
		error("FALHOU: " .. msg, 2)
	end
end
math.randomseed(7)

-- Um carro andando em linha reta: `speed(t)` diz a velocidade; devolve as batidas que o mod ouviu.
local function dirige(secs: number, dt_of: (number) -> number, speed: (number) -> number, im: any?, x0: number?): { any }
	local m = im or novo()
	local t, x, hits = 0.0, x0 or 0.0, {}
	while t < secs do
		local dt = dt_of(t)
		t += dt
		local v = speed(t)
		x += v * dt
		local f = Guard.crash_force(m, "carro", v, x, 0, 0, dt)
		if f > 0 then
			table.insert(hits, { t = t, f = f })
		end
	end
	return hits
end
local function liso(): number return 1 / 60 end
local function engasga(): number return if math.random() < 0.05 then 0.25 else 0.012 + math.random() * 0.02 end

-- 1) Dirigir normal nunca chia: acelerar, frear no talo, freio de mao, semaforo, morro.
for volta = 1, 60 do
	local freio = 6 + math.random() * 14 -- ate 20 m/s2: mais do que qualquer carro do jogo freia
	local v, alvo = 0.0, 40.0
	local ant = 0.0
	local h = dirige(120, if volta % 2 == 0 then liso else engasga, function(t)
		local dt = t - ant
		ant = t
		if math.random() < dt / 4 then alvo = math.random() * 65 end
		v += math.clamp(alvo - v, -freio * dt, 9 * dt)
		return math.max(0, v + (math.random() - 0.5) * 0.6)
	end)
	ok(#h == 0, "chiou dirigindo normal, volta " .. volta .. " freio " .. freio)
end

-- 2) Pancada de verdade: sempre percebida, uma vez, e mais forte quanto mais rapido.
for _, quadro in { liso, engasga } do
	local antes = 0.0
	for _, v in { 10, 18, 28, 45, 70 } do
		local h = dirige(6, quadro, function(t) return if t < 3 then v else v * 0.25 end)
		ok(#h == 1, "a " .. v .. " m/s ouviu " .. #h .. " batidas")
		ok(h[1].t - 3 < 0.6 and h[1].f >= antes and h[1].f <= 1, "forca ou hora errada a " .. v)
		antes = h[1].f - 0.05
	end
end
-- espalhada em tres quadros, como o motor de fisica costuma fazer
ok(#dirige(5, liso, function(t) return if t < 3 then 25 elseif t < 3.03 then 21 elseif t < 3.05 then 17 else 12 end) == 1, "pancada em 3 quadros")
-- encostada leve e carro parado que leva um empurrao: nao
ok(#dirige(5, liso, function(t) return if t < 3 then 25 else 22 end) == 0, "raspao leve chiou")
ok(#dirige(5, liso, function(t) return if t < 3 then 5 else 0 end) == 0, "batida devagar chiou")

-- 3) Demolicao: batendo a cada segundo por 3 minutos, o chiado vai rareando.
local h = dirige(180, liso, function(t) return if t % 1.0 < 0.7 then 30 else 6 end)
ok(#h >= 5 and #h <= 24, "em 3 minutos de batidas chiou " .. #h .. " vezes")
for i = 2, #h do
	ok(h[i].t - h[i - 1].t >= 2.9, "chiados colados")
end

-- 4) Teleporte, troca de carro, leitura estragada e congelamento nao sao batida.
do
	local im = novo()
	for i = 1, 200 do Guard.crash_force(im, "a", 40, i * 0.7, 0, 0, 1 / 60) end
	ok(Guard.crash_force(im, "a", 0, 9000, 50, 3, 1 / 60) == 0, "teleporte")
	for i = 1, 200 do Guard.crash_force(im, "a", 40, 9000 + i * 0.7, 0, 0, 1 / 60) end
	ok(Guard.crash_force(im, "b", 0, 9140, 0, 0, 1 / 60) == 0, "trocou de carro")
	for i = 1, 200 do Guard.crash_force(im, "b", 40, 9140 + i * 0.7, 0, 0, 1 / 60) end
	ok(Guard.crash_force(im, "b", 0 / 0, 9280, 0, 0, 1 / 60) == 0, "velocidade invalida")
	ok(im.peak == im.peak, "a memoria ficou invalida")
	-- o F3 congela o mundo: a mesma velocidade por 1 minuto
	for _ = 1, 3600 do ok(Guard.crash_force(im, "b", 30, 9280, 0, 0, 1 / 60) == 0, "congelado") end
end

-- 5) Ouvido de balada.
local function ouvido(im: any, dentro: number, fora: number): (number, number, number)
	local pior, duracao, minimo = 0.0, 0.0, 1.0
	for _ = 1, math.floor(dentro * 60) do
		local m, g = Guard.ear_step(im, true, 1 / 60)
		ok(m == 0 and g == 1, "abafou dentro da balada")
	end
	for _ = 1, math.floor(fora * 60) do
		local m, g = Guard.ear_step(im, false, 1 / 60)
		pior, minimo = math.max(pior, m), math.min(minimo, g)
		if m > 0 then duracao += 1 / 60 end
	end
	return pior, duracao, minimo
end
do
	local im = novo()
	local p, d, g = ouvido(im, 60, 60)
	ok(p == 0 and d == 0 and g == 1, "um minuto ja abafou")
	p, d, g = ouvido(im, 600, 120)
	ok(p > 0.25 and p <= 0.33 and d > 15 and d < 24 and g >= 0.85, "dez minutos: " .. p .. " " .. d .. " " .. g)
	p, d = ouvido(im, 600, 120)
	ok(p == 0, "abafou de novo em menos de 20 minutos")
	ouvido(im, 1, 1300)
	p = ouvido(im, 240, 60)
	ok(p > 0.1, "nunca mais abafou")
	-- entra e sai pela porta sem parar: nao pisca
	im = novo()
	for _ = 1, 300 do
		for _ = 1, 30 do ok(Guard.ear_step(im, true, 1 / 60) == 0, "x") end
		for _ = 1, 30 do ok(Guard.ear_step(im, false, 1 / 60) == 0, "piscou na porta") end
	end
end

-- 6) Rua na chuva.
do
	local im = novo()
	local function chove(r: number, livre: boolean, secs: number): (number, number)
		local maior, ant = 0.0, im.crowd
		local c = ant
		for _ = 1, math.floor(secs * 60) do
			c = Guard.crowd_step(im, r, livre, 1 / 60)
			maior = math.max(maior, math.abs(c - ant))
			ant = c
			ok(c >= 0.44 and c <= 1.0, "fora do limite: " .. c)
		end
		return c, maior
	end
	local c, salto = chove(1.0, true, 60)
	ok(math.abs(c - 0.45) < 0.01 and salto < 0.001, "temporal " .. c)
	c, salto = chove(0.0, true, 60)
	ok(c == 1.0 and salto < 0.001, "as pessoas nao voltaram")
	ok(chove(0.12, true, 60) == 1.0, "garoa esvaziou a rua")
	chove(1.0, true, 60)
	ok(chove(1.0, false, 40) == 1.0, "missao ou boate ficou vazia")
	im.on = false
	ok(chove(1.0, true, 60) == 1.0, "desligado e ainda esvaziou")
end
print("imersao: " .. n .. " conferencias, tudo certo")
