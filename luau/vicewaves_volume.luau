--!nonstrict
-- ViceWaves: volume no carrossel de radios. Com o carrossel aberto, Y aumenta e B abaixa (teclado: = e -).
-- Vale para todas as radios: as nossas, as Ao Vivo e as originais do jogo. Fica guardado para a proxima vez.
-- Ideia do RadioVolume, de LoronsoDev, e do Radio Volume Control, de SpurgtFuglen (os dois com licenca MIT).

local PASSO = 0.05
local ESPERA, REPETE = 0.40, 0.09 -- segurar o botao continua mudando
-- Descer do carro usa o mesmo Y: com o carrossel aberto ele so muda o volume.
local SAIR = { 0xCEFD9220, 0xFEFAB9B4 } -- INPUT_ENTER, INPUT_VEH_EXIT

local aberto, vol, visto, alfa = false, 1, 99, 0
local pede, segura, solta = 0, 0, 0
local controle, ps = true, false
local aparelho, olha = -1, 0 -- 0 teclado, 1 Xbox, 2 PlayStation
local esquerda = 0 -- segundos que ainda valem desde a ultima seta esquerda

local function campo(m, nome)
	if type(m) == "table" then return m[nome] end
	local v = type(m) == "string" and string.match(m, '"' .. nome .. '"%s*:%s*([%w%.%-]+)')
	if v == "true" then return true elseif v == "false" then return false end
	return tonumber(v or "")
end

vise.events.on("vicewaves:carrossel", function(m)
	local o, v = campo(m, "open"), campo(m, "vol")
	if type(o) ~= "boolean" then return end
	-- Batida forte tambem liga o aviso do jogo. No controle, so vale se a pessoa abriu com a seta esquerda.
	if o and not aberto and aparelho > 0 and esquerda <= 0 then return end
	if o and not aberto and type(v) == "number" then vol = math.clamp(v, 0, 1) end
	if o and not aberto then
		-- No PlayStation os botoes aparecem como triangulo e bolinha.
		local ok, tipo = pcall(vise.input.pad_type)
		ps = ok and (tipo == "dualshock" or tipo == "dualsense")
	end
	aberto, visto = o, 0
end)

local function apertado(f, nome)
	local ok, r = pcall(f, nome)
	return ok and r == true
end

local function muda(sentido)
	local novo = math.clamp(math.round(vol / PASSO + sentido) * PASSO, 0, 1)
	if novo == vol then return end
	vol = novo
	pcall(vise.events.emit, "vicewaves:cmd", { action = "wheel_volume", value = vol })
end

-- O painel F3 mostra so os botoes do aparelho em uso: teclado ou controle, nunca os dois.
local TECLAS = { "UP", "DOWN", "LEFT", "RIGHT", "RETURN", "ENTER", "TAB", "F3", "W", "A", "S", "D", "SPACE", "ESCAPE" }
local BOTOES = { "A", "B", "X", "Y", "DPAD_UP", "DPAD_DOWN", "DPAD_LEFT", "DPAD_RIGHT", "LT", "RT" }

local function algum(f, lista)
	for _, n in ipairs(lista) do
		if apertado(f, n) then return true end
	end
	return false
end

local function ve_aparelho()
	local i, novo = vise.input, aparelho
	if algum(i.is_down, TECLAS) then
		novo = 0
	elseif algum(i.pad_is_down, BOTOES) then
		local ok, tipo = pcall(i.pad_type)
		novo = (ok and (tipo == "dualshock" or tipo == "dualsense")) and 2 or 1
	end
	if novo ~= aparelho then
		aparelho = novo
		pcall(vise.events.emit, "vicewaves:cmd", { action = "pad_kind", value = novo })
	end
end

vise.on_tick(function(dt)
	esquerda = math.max(0, esquerda - dt)
	if apertado(vise.input.pad_is_down, "DPAD_LEFT") then esquerda = 0.6 end
	olha = olha - dt
	if olha <= 0 then
		olha = 0.1
		ve_aparelho()
	end
	visto = visto + dt
	-- Sem noticia do plugin por mais de 1,5 s, vale como fechado.
	if visto > 1.5 then aberto = false end
	if aberto then solta = 0.35 else solta = math.max(0, solta - dt) end
	if solta > 0 and vise.native.available() then
		-- Um instante a mais depois de fechar, para o dedo ainda no Y nao fazer descer do carro.
		for _, h in ipairs(SAIR) do pcall(vise.native.call, "PAD::DISABLE_CONTROL_ACTION", "i32,u32,b->", 0, h, false) end
	end
	if not aberto then
		pede = 0
		return
	end
	local i = vise.input
	local cima, baixo = apertado(i.pad_is_down, "Y"), apertado(i.pad_is_down, "B")
	if cima or baixo then controle = true end
	if apertado(i.is_down, "EQUALS") or apertado(i.is_down, "ADD") then cima, controle = true, false end
	if apertado(i.is_down, "MINUS") or apertado(i.is_down, "SUBTRACT") then baixo, controle = true, false end
	local quer = 0
	if cima and not baixo then quer = 1 elseif baixo and not cima then quer = -1 end
	if quer ~= pede then
		pede, segura = quer, ESPERA
		if quer ~= 0 then muda(quer) end
	elseif quer ~= 0 then
		segura = segura - dt
		if segura <= 0 then
			segura = REPETE
			muda(quer)
		end
	end
end)

local function texto(t, x, y, alto, a)
	local o = math.max(1, alto * 0.06)
	for _, d in ipairs({ { -o, 0 }, { o, 0 }, { 0, -o }, { 0, o } }) do
		vise.ui.draw_text_px(x + d[1], y + d[2], t, alto, 0, 0, 0, 0.8 * a, 2, 1)
	end
	vise.ui.draw_text_px(x, y, t, alto, 1, 1, 1, a, 2, 1)
end

local function botao(t, x, y, k, a)
	local r = 13 * k
	if controle and ps then
		vise.ui.draw_rect(x - r, y - r, r * 2, r * 2, 0.10, 0.10, 0.13, a, r)
		if t == "B" then
			vise.ui.draw_rect(x - 7 * k, y - 7 * k, 14 * k, 14 * k, 0.95, 0.35, 0.38, a, 7 * k)
			vise.ui.draw_rect(x - 4.8 * k, y - 4.8 * k, 9.6 * k, 9.6 * k, 0.10, 0.10, 0.13, a, 4.8 * k)
		else
			for n = 0, 12 do
				local m = (n + 1) * 0.58 * k
				vise.ui.draw_rect(x - m, y + (n - 8) * k, m * 2, 1.1 * k, 0.25, 0.85, 0.68, a, 0)
			end
			for n = 4, 10 do
				local m = (n - 3) * 0.58 * k
				vise.ui.draw_rect(x - m, y + (n - 8) * k, m * 2, 1.1 * k, 0.10, 0.10, 0.13, a, 0)
			end
		end
		return
	end
	vise.ui.draw_rect(x - r, y - r, r * 2, r * 2, 0.97, 0.97, 0.97, a, controle and r or 4 * k)
	vise.ui.draw_text_px(x, y - 9 * k, t, 17 * k, 0.08, 0.08, 0.10, a, 2, 1)
end

vise.ui.on_hud(function(dt)
	if type(dt) ~= "number" or dt <= 0 or dt > 0.2 then dt = 1 / 60 end
	alfa = math.clamp(alfa + (aberto and dt / 0.15 or -dt / 0.20), 0, 1)
	if alfa <= 0 then return end
	local w, h = vise.ui.viewport_size()
	if not w or w <= 0 or h <= 0 then return end
	-- Logo abaixo do nome da musica e do artista, no mesmo tamanho da barra LB/RB do jogo.
	local k, cx, a = h / 1080, w * 0.5, alfa
	texto(vol <= 0 and "SEM SOM" or string.format("VOLUME %d%%", math.round(vol * 100)), cx, 314 * k, 24 * k, a)
	local larg, y = 204 * k, 358 * k
	local x = cx - larg * 0.5
	vise.ui.draw_rect(x, y - 2 * k, larg, 4 * k, 0.40, 0.40, 0.42, 0.9 * a, 2 * k)
	vise.ui.draw_rect(x, y - 2 * k, larg * vol, 4 * k, 1, 0.18, 0.63, a, 2 * k)
	vise.ui.draw_rect(x + (larg - 13 * k) * vol, y - 4 * k, 13 * k, 8 * k, 1, 1, 1, a, 1 * k)
	botao(controle and "B" or "-", x - 32 * k, y, k, a)
	botao(controle and "Y" or "=", x + larg + 32 * k, y, k, a)
end)

vise.log("ViceWaves volume: pronto (carrossel aberto: Y aumenta, B abaixa)")
