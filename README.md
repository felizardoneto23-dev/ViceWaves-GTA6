# ViceWaves — Rádios Customizadas, Podcasts & Baladas 3D para GTA VI

[![Baixar Última Versão](https://img.shields.io/badge/Download-Última_Versão_(v0.8.7)-22c55e?style=for-the-badge)](https://github.com/felizardoneto23-dev/ViceWaves-GTA6/releases/latest)

**ViceWaves** coloca **suas próprias músicas, podcasts e som 3D de balada** dentro do **GTA VI (build 1.0.2.1 / VODKA, Vodka Continued, Tequila, LMB no Windows ou PengVIn no Linux / VISE v0.5.0+)** — integrado à roda nativa de rádios do carro (`L1`/`R1`), caixinhas de som da casa e boates.

> **ATENÇÃO — Onde baixar para jogar:**
> - **Windows:** não clique no botão verde **Code**! Baixe o arquivo **`ViceWaves-v0.8.7-windows-x64.zip`** pronto para jogar na página de **[Releases](https://github.com/felizardoneto23-dev/ViceWaves-GTA6/releases/latest)**.
> - **Linux (PengVIn):** use o instalador de 1 comando na seção **[Instalação no Linux (PengVIn)](#-instalação-no-linux-pengvin)** logo abaixo.

> ## 🔄 JÁ TEM O MOD? PARA ATUALIZAR:
> **Feche o jogo e dê duplo clique em `Atualizar_ViceWaves.bat`.**
> Ele fica na **pasta do jogo, ao lado do `vodka.exe` ou `vodka-continued.exe`** (no **LMB**, dentro da pasta **`bin`**, ao lado do `larp.exe`). Não precisa baixar de novo nem trocar pasta, e as suas músicas ficam intactas.

---

## Instalação em 3 Passos (1 Clique, Sem Complicação)

### Pré-requisitos
- Windows 10/11 (64 bits) com **VODKA**, **Vodka Continued**, **Tequila**, **LMB / LarpMoreBetter** ou **CNF 2.0** (experimental) (`GTA VI 1.0.2.1`)
- **VISE v0.5.0+** já instalado na pasta do VODKA / Vodka Continued / Tequila (arquivo `vise_core.dll` na mesma pasta de `vodka.exe`, `vodka-continued.exe` ou `tequila.exe`). No **LMB**, instale o VISE pela parte de **Mods** do `larp-launcher.exe`

### Passo a passo
1. Baixe **`ViceWaves-v0.8.7-windows-x64.zip`** em **[Releases](https://github.com/felizardoneto23-dev/ViceWaves-GTA6/releases/latest)** e **extraia o `.zip`** em qualquer pasta (ex.: Área de Trabalho ou Downloads).
2. **Feche o GTA VI** se estiver aberto.
3. Dê um **duplo clique em `Instalar_ViceWaves.bat`**.
   - Ele encontra a pasta do VODKA, Vodka Continued ou LMB sozinho (ou abre uma janela para você escolher a pasta onde está o `vodka.exe`, `vodka-continued.exe` ou `larp-launcher.exe`). Se achar mais de um, pergunta em qual instalar.
   - Também dá para **arrastar a pasta do jogo para cima do `Instalar_ViceWaves.bat`**.
   - **No LMB:** ele ajusta `frame_gen_compat = off` no `vise.ini`, porque sem isso o rádio toca mas o painel `F3` não aparece. O painel não funciona junto com a geração de quadros (FG).
   - Copia o plugin `.asi`, o script `.luau`, ativa `enable_overlay = true` no `vise.ini` e **nunca apaga suas músicas**.
4. Abra o jogo e aperte **`F3`** (ou **`LB + D-Pad Cima`** no controle) para abrir a grade de rádios!

---

## 🐧 Instalação no Linux (PengVIn)

O **ViceWaves v0.8.4+** roda nativamente no **Linux** com **PengVIn + VISE** (áudio nativo PipeWire/ALSA, painel `F3` completo, **Extras & Mods**, **Clima Vivo** e **Smart Trunk v1.1.0**).

### Pré-requisitos
- **PengVIn** instalado (com `git`, `cargo`, `cc`, `curl` e `python3`).
- **VISE** instalado e ativado dentro do launcher: **PengVIn → Mods → Explorar → VISE → Instalar**.

### Instalar ou atualizar (1 comando)
Com o **GTA VI fechado**, rode no terminal:
```sh
curl -sSfL https://raw.githubusercontent.com/felizardoneto23-dev/ViceWaves-GTA6/main/instalar-linux.sh | bash
```
- Compila `libvicewaves_pengvin.so` usando o próprio SDK do seu PengVIn (`pengvin-mod` + `vise-bridge`).
- Copia os scripts Luau e ativa `vicewaves = true` **sem apagar suas músicas, `clubs.json` ou histórico**.
- **Pack Completo de músicas:** salve o `pack-manifest.json` (do canal `#baixar-packs` no Discord) em `~/Downloads` e rode o comando acima de novo (ou passe `--pack /caminho/pack-manifest.json`). Ele baixa com retomada, confere o **SHA-256** e extrai em `~/.local/share/PengVIn/mods/vicewaves/scripts/vicewaves_stations/`.

---

## 🔄 Como Atualizar Quando Sair Versão Nova

**Resumo: feche o jogo → duplo clique em `Atualizar_ViceWaves.bat`.** Só isso.

1. **Feche o GTA VI**. Com o jogo aberto o Windows trava o plugin e a atualização não entra.
2. Abra a **pasta do VODKA / Vodka Continued (onde está o `vodka.exe` ou `vodka-continued.exe`)** ou a **pasta `bin` do LMB (onde está o `larp.exe`)** e dê um **duplo clique em `Atualizar_ViceWaves.bat`**.
3. Pronto! Ele baixa a versão mais recente aqui do GitHub, confere a integridade **SHA-256** e atualiza apenas o plugin e o script.
   - **Suas músicas, capas, packs e baladas (`clubs.json`) ficam 100% intactos!**

**Não achou o `Atualizar_ViceWaves.bat` na pasta do jogo?** Ele só existe se o mod foi instalado pelo `Instalar_ViceWaves.bat`. Baixe o `.zip` novo em [Releases](https://github.com/felizardoneto23-dev/ViceWaves-GTA6/releases/latest), extraia e rode o `Instalar_ViceWaves.bat` de novo: é seguro, ele não apaga suas músicas e passa a deixar o atualizador na pasta.

---

## Como Colocar Suas Músicas e Packs (`.vwpack` / `.zip`)

> Este repositório **não** inclui MP3s protegidos por direitos autorais — vêm apenas pastas prontas com capas e pequenos áudios de teste.

### Jeito 1 — Jogando seus MP3 / WAV / FLAC / M4A nas pastas
Abra dentro da pasta do VODKA (no LMB, dentro da pasta `bin`):
```text
scripts\vicewaves_stations\
```
Cada pasta dentro dela vira um quadradinho no painel **`F3`**:
- Coloque seus arquivos `.mp3`, `.wav`, `.ogg`, `.flac` ou `.m4a` dentro da pasta da estação que quiser.
- **(Opcional)** Crie/use a subpasta **`hits\`** dentro da estação para músicas que devem ter prioridade na rotação (2 hits : 1 faixa normal).
- **(Opcional)** Crie/use a subpasta **`vinhetas\`** para locuções/vinhetas de DJ que tocam a cada X músicas.
- Aperte **`F11`** com o painel `F3` aberto para recarregar as músicas na hora, sem fechar o jogo!

### Jeito 2 — Instalando Packs prontos da comunidade (`.vwpack` / `.zip`)
1. Pegue o arquivo `.vwpack` ou `.zip` de um pack.
2. Jogue ele em `scripts\vicewaves_stations\packs\`.
3. Ao abrir o jogo (ou apertar **`F11`** dentro do `F3`), o ViceWaves extrai com segurança e move o arquivo instalado para `.packs_installed\`.

### Jeito 3 — Pack Completo de músicas (distribuído à parte, fora do GitHub)
O Pack Completo (20 pastas / 19 estações + `_smart`, 1.178 faixas, 153 vinhetas, 5,39 GB — Pack v0.8.2) **não fica neste repositório** por causa dos direitos autorais das músicas — o link é divulgado só no Discord do projeto, junto com o arquivo `pack-manifest.json`.
1. Instale/atualize o mod normalmente (passos acima).
2. Coloque o `pack-manifest.json` do Discord na mesma pasta do `Atualizar_ViceWaves.bat`.
3. Feche o jogo e dê duplo clique em `Atualizar_ViceWaves.bat`. Depois do mod, ele pergunta se quer baixar o pack: baixa com retomada automática, confere o **SHA-256** e instala **sem apagar nada seu** (o seu `clubs.json` é preservado).
   - Só ver as versões, sem baixar: `.\scripts\vicewaves_updater.ps1 -Verificar`
   - Alternativa manual: baixe o `.zip` do pack, extraia e rode o `Instalar_Pack_ViceWaves.bat` que vem dentro.
> O pack completo passa de 2 GB, então **não** o jogue em `packs\` (o limite de extração dentro do jogo é de 2 GB). Use o atualizador ou o instalador.

Para criar um pack da sua estação e compartilhar com amigos:
```powershell
.\tools\export-pack.ps1 -StationDir "C:\Jogos_C\GTA_VI_Vodka\scripts\vicewaves_stations\05_Brasilidades_FM"
```

---

## Roda Nativa do Carro (`L1`/`R1`) + Favoritos `[1..4]`

- No menu **`F3`**, navegue até qualquer estação e aperte **`F`** (ou direto **`1`**, **`2`**, **`3`** ou **`4`**) para colocar aquela rádio direto na roda nativa do carro (`L1`/`R1`) e nas caixinhas da casa.
- Os títulos, artistas e capas aparecem no HUD nativo do jogo — mantendo intactas todas as outras rádios originais.
- O prompt nativo `[R2] DANÇAR` funciona normalmente com todas as estações na roda.

---

## Sistema de Baladas 3D (`clubs.json`)

As baladas ficam em `scripts\vicewaves_stations\clubs.json` (já vem com a **NINE1NINE** configurada):
- **Marcar/desmarcar um bar ou boate no jogo:** vá até o local a pé, abra o **`F3`** e aperte **`B`**. Ele salva no `clubs.json` e aplica acústica de pista (sub-grave, reverb estereofônico e grave abafado do lado de fora).
- **Recursos configuráveis no `clubs.json`:**
  - **`entry_track`**: música que dispara do `0:00` assim que você entra na boate e depois segue a estação normal.
  - **`mission_entry_track`**: música especial só quando entra durante uma missão (sem precisar saber o nome da missão antes).
  - **`schedule`**: troca a estação por horário e dia da semana (`start_hour`, `end_hour`, `days`).
  - **`rotation`**: alterna entre estilos a cada X minutos sem cortar a música atual no meio.

---

## Vinhetas Cinematográficas (DJ Dinâmico & Podcasts)

Além de jogar áudios soltos em `vinhetas\`, você pode organizar subpastas por **momento do jogo** para o locutor reagir automaticamente ao que está acontecendo:

| Subpasta dentro de `vinhetas\` | Quando toca automaticamente |
| --- | --- |
| `geral\` *(ou raiz)* | Vinhetas normais de transição entre músicas |
| `noite\` | À noite / madrugada no relógio do jogo (`19h–04h`) |
| `manha\` | De manhã (`05h–11h`) |
| `tarde\` | À tarde / pôr do sol (`12h–18h`) |
| `chuva\` | Quando está chovendo / tempestade em Vice City |
| `velocidade\` | Quando você acelera forte de carro/moto (`≥ 135 km/h`) |
| `policia\` | Quando está em fuga com nível de procurado ativo |
| `carro\` | Falas para quem está dirigindo na estrada |
| `balada\` | Quando está tocando no sistema de baladas 3D |
| `abertura\` *(Podcast)* | Vinheta de abertura ao iniciar um episódio novo do `0:00` |
| `encerramento\` *(Podcast)* | Vinheta de transição ao terminar um episódio antes do próximo |

> **Truque cinematográfico `__NomeDaMusica`:**
> Se você gravar uma fala anunciando uma música — ex.: *"rapaz, já tá dirigindo nessa noite incrível, vou tocar uma música pra tu curtir, receba!"* — salve o arquivo como:
> `vinhetas\noite\fala_receba__Starboy.mp3`
> Assim que o DJ soltar essa fala (abaixando a batida no momento certo), o ViceWaves coloca **Starboy** para entrar no fade-in logo embaixo do final da voz!

- **Modo Podcast inteligente:** quando você retoma um episódio do meio (`> 3s`), o podcast volta direto de onde parou sem interromper a conversa; a vinheta de `abertura\` toca só quando um episódio novo começa do início.

---

## Novidades da v0.8.7 — Rádios Ao Vivo Corrigidas & FMs de Cada Região

- **Rádios Ao Vivo que ficavam só no chiado:** a **Metropolitana FM** e a **SBS PopAsia** usam um tipo de áudio que o mod não reconhecia. Agora tocam.
- **Troca automática:** se o endereço de uma rádio Ao Vivo não vira som, o mod passa para o endereço reserva, quando existe, e anota o motivo no `vise.log`.
- **+15 FMs conhecidas de cada região, com locutor (44 Ao Vivo no total):** Band FM, Kiss FM, Nova Brasil e Transcontinental (São Paulo), Rádio Globo (Rio), Itatiaia, Jovem Pan BH e Liberdade (Minas), Piatã e Bahia FM (Salvador), Clube FM (Recife), Jangadeiro (Fortaleza), Massa FM (Curitiba), Liberal (Belém) e Difusora (Manaus).
- **"Com locutor"** aparece embaixo do nome das FMs que têm locutor e programação.
- **Capas novas:** 15 rádios do mod ganharam capa com identidade própria. Quem já tem o mod continua com as capas atuais.
- **Capas das rádios Ao Vivo:** as 44 ganharam capa própria no lugar da cinza, com o nome e o lugar de cada rádio. Chegam para todos pelo atualizador. São desenhos originais, não os logos oficiais.
- **Todas as músicas tocam:** cada rádio agora passa por todas as músicas dela antes de repetir, mesmo em sessões curtas e dias diferentes. Música nova na pasta entra na frente. Antes, as mais conhecidas voltavam cedo demais e algumas quase não apareciam.

---

## Novidades da v0.8.6 — Clima em Missão, F6 Rápido & CNF 2.0 (experimental)

- **Mudar o clima durante a missão:** apertar **`F6`** em missão agora pergunta **"O clima da missão vai mudar. Tem certeza?"**. Aperte `F6` de novo para confirmar e escolher; sem resposta, nada muda. Antes o `F6` era ignorado sem explicação.
- **`F6` responde rápido:** se o céu do jogo estava no meio de uma mudança, sua escolha podia esperar até 60 segundos. Agora espera no máximo 4.
- **Clima Vivo corrigido:** o aviso "CHUVA CHEGANDO" não fica mais preso ao voltar para o automático, o mod não agenda mais chuva ou sol por cima da sua escolha, o nevoeiro denso também se dissipa sozinho e o volume do rádio acompanha a chuva também durante missões.
- **Carrossel de rádios do carro:** a rádio que ficava no lugar da **LJR** (ou da **WorldWide FM**) podia aparecer com o logo original do jogo; agora usa a capa certa. No modo **Todas**, as rádios de balada e cabaré com músicas também entram.
- **Painel `F3` em telas acima de 1080p:** corrigido o aviso falso de falta de memória no topo do painel.
- **CNF 2.0 (experimental):** `Instalar_ViceWaves.bat`, `Atualizar_ViceWaves.bat` e o instalador do pack agora reconhecem a pasta do **CNF 2.0** (`cnf.exe`). O pack também passa a reconhecer o **Tequila**.

> **CNF 2.0:** o VISE 1.2.6 ainda não aceita esse port por completo. Até o VISE lançar o suporte, a roda do carro pode ficar sem as capas do mod e o jogo pode fechar ao salvar com alguns mods de script. Faça uma cópia do seu save antes.

---

## Novidades da v0.8.5 — Roda Completa de 22 Estações com Capas Simultâneas, Rótulo Exato & Suporte ao Tequila

- **Todas as 17..22 capas na roda nativa ao mesmo tempo (`pic_binds=3/3`):** eliminado o teto antigo de 16 capas do `picture_bind` do VISE! O `vicewaves_audio.asi` agora encadeia 3 hooks atômicos por ponteiro (`0x04037A10`, `0x013B8A20`, `0x015BE960`, compatível tanto com os detours mid-prologue `+0x12`/`+0x19`/`+0x11` do VODKA quanto com os relays do Tequila) para exibir até **22 estações simultâneas** com suas capas reais nos modos **Todas** e **Ao Vivo** — incluindo **Rock FM** e **Sinfonia do Abismo** juntas sem nenhuma sumir.
- **22 vagas contínuas na roda (sem buraco da `LJR`):** adicionados os nomes originais do `slot 11` (`radio_leonida_jazz_radio`, LJR) e do `slot 21` (`radio_wwfm`, WorldWide FM), preenchendo a roda em bloco contínuo.
- **Correção do nome da música/artista na roda (`active_hash`):** o título e artista da música tocando agora aparecem apenas na estação ativa, sem vazar para outras rádios ao girar a roda.
- **Suporte nativo ao Tequila (Windows):** o plugin (`resolve_stations_dir` para `native\tequila.exe`), o `Instalar_ViceWaves.bat` e o `Atualizar_ViceWaves.bat` agora reconhecem automaticamente pastas do **Tequila** (`tequila.exe`).
- **Paleta de iluminação Velvet Cabaret (`VelvetRoseSplit` / `VelvetVioletRose`):** iluminação dedicada em tons carmim, rosa-magenta e violeta-bordô para cabarés (`Jack of Hearts` / `Delights Cabaret`).

> O **Pack Completo v0.8.2** de músicas (nova rádio **Rock FM**, 1.178 faixas, 153 vinhetas, 5,39 GB) **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.8.4 — Suporte Nativo ao Linux (PengVIn + VISE)

- **Suporte nativo ao Linux (PengVIn + VISE):** o mesmo **ViceWaves** agora roda no Linux com áudio nativo PipeWire/ALSA, grade `F3` completa (cabeçalho, abas, capas, volume e seção **Extras & Mods**), roda nativa de rádios, podcasts, vinhetas, clima vivo e **Smart Trunk v1.1.0**.
- **Instalador/atualizador Linux de 1 comando (`instalar-linux.sh`):** compila `libvicewaves_pengvin.so` usando o próprio SDK do PengVIn, preserva suas músicas/`clubs.json`/histórico e também baixa/verifica o **Pack Completo** via `pack-manifest.json`.
- **Fix automático do painel `F3` no Linux (`Guard.hud_canvas_upload`):** no PengVIn Linux o port do VISE só permite `canvas_create`/`canvas_update` dentro de `vise.ui.on_hud`. O script detecta isso automaticamente (incluindo os cards de **Extras & Mods**) e mantém o Windows 100% inalterado.
- **Pasta `pengvin/` oficial** com `src/lib.rs`, `mod.toml` e `README.md`.

> O **Pack Completo v0.8.2** de músicas (nova rádio **Rock FM**, 1.178 faixas, 153 vinhetas, 5,39 GB) **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.8.3 — Seção "Extras & Mods" no F3 + Smart Trunk v1.1.0

- **Nova seção `Extras & Mods` dentro do `F3`:** aperte **`Tab`** (ou **`D-Pad Cima`** no controle) para alternar entre **`Rádio`** e **`Extras & Mods`** — mesmo visual limpo do painel, reunindo os **7 módulos** com status colorido (`LIGADO`, `MANUAL`, `SEM TREMOR`, `DESLIGADO`) e alternância por **`Enter` / `A`** ou tecla direta: **`K`** (Clima Vivo), **`N`** (Céu Fechado na Chuva), **`H`** (Sem Distorção de Calor), **`P`** (Rádio no Mapa/Pausa), **`T`** (Entrada Variada), **`E`** (Imersão & Grave) e **`U`** (Smart Trunk).
- **Smart Trunk `v1.1.0` integrado (MIT):** junta sacolas de saque pela metade no porta-malas (`A`/`Shift` atrás do carro, ou automático ao abrir o jogo e ao guardar uma bolsa). Controlável ao vivo no `F3` entre **Manual**, **Automático** e **Desligado**. Requer **VISE `1.0.0+`** (ignorado com segurança em versões anteriores). Créditos em [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md).

> O **Pack Completo v0.8.2** de músicas (nova rádio **Rock FM**, 1.178 faixas, 153 vinhetas, 5,39 GB) **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.8.2 — Clima Vivo Completo, Céu Fechado, Sem Calor, Rádio no Mapa, Vodka Continued & Pack Completo v0.8.2

- **13 climas reais do GTA VI (`am_*`) no `F6`:** `Ensolarado`, `Nublado`, `Neblina de Verão`, `Encoberto`, `Nevoeiro`, `Nevoeiro Denso`, `Garoa`, `Chuva Fraca`, `Chuva`, `Chuva Forte`, `Chuva e Trovões`, `Tempestade` e `Furacão` (raro: ~1% ao abrir e intervalo mínimo de 14 dias no jogo), com mar/vento/poças acoplados e restauração automática após missões.
- **Hora do Dia rápida (`Shift + F6`):** alterna direto entre 7 horários.
- **Novos controles no `F3`:** `N` (Céu Fechado na Chuva), `H` (Sem Distorção de Calor), `P` (Rádio suave no Mapa/Pausa) e `T` (Entrada Variada atrás da tela preta). Os atalhos `M`, `V`, `E`, `K`, `Q` e `D` continuam iguais.
- **Suporte ao Vodka Continued:** instalador, atualizador e instalador do pack reconhecem também `vodka-continued.exe` (além de `vodka.exe` e `larp.exe` do LMB).
- **Novo Pack Completo v0.8.2 (distribuído à parte, fora do GitHub):** **20 pastas (19 estações + `_smart`), 1.178 faixas, 153 vinhetas (5,39 GB)** — inclui a nova rádio **`19_Rock_FM` — Rock FM (+101 músicas!)** e **+38 músicas novas** em 9 estações (`17_Nitro_FM` +9, `06_Baile_da_Rua` +8, `03_SubZero_140` +4, `09_Balada_VIP` +4, `15_Forro` +4, `13_Anime` +3, `01_CDR_2000` +2, `05_Brasilidades_FM` +2 e `11_Chuva_e_Madrugada` +2). Baixe pelo link do Google Drive + novo `pack-manifest.json` no Discord (`#baixar-packs`).

---

## Novidades da v0.8.1 — Agora Também no LMB

- **Funciona no LMB (LarpMoreBetter):** rádio, roda de estações, painel `F3` e som dos carros, com as mesmas músicas do VODKA.
- **Instalador e atualizador reconhecem o LMB** e usam a pasta `bin`. Com VODKA e LMB no PC, o instalador pergunta em qual instalar.
- **Painel `F3` no LMB:** o instalador já ajusta o `vise.ini`. O painel não funciona junto com a geração de quadros (FG).

> O **Pack Completo v0.7.0** de músicas **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.8.0 — A Cidade no Ritmo

- **Grave que se sente:** o controle treme com o grave na balada e perto do seu carro com o porta-malas aberto, e a luz do carro pisca na batida (no máximo duas vezes por segundo).
- **Rádio com a cidade:** boletim do tempo, cada noite com seu tema e cada região com seu som.
- **Carros dos outros:** o próprio GTA VI decide quem passa de rádio ligado e em qual estação. O som sai abafado com o carro fechado, mais claro com a porta aberta, e as rádios originais tocam um pouco mais baixo, com o mesmo grave.
- **Barco:** os dos outros ficam mudos; o seu toca ao entrar e continua como você deixou ao sair.
- **Você pega o carro e a música continua:** a rádio que você ouvia da rua é a mesma quando entra nele.
- **`F3`:** `E` controla vibração e efeitos, `D` cala o DJ e o boletim, `V` liga um som diferente para cada carro.

> O **Pack Completo v0.7.0** de músicas **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.7.8 — Cada Carro com Seu Som, Mais Leve e Mais Rápido

- **Consertos:** música em `.m4a` agora abre; FLAC, OGG e MP3 variável entram no ponto certo da rádio, sem cortar o fim; bater o carro só faz o rádio chiar por um instante, sem calar a música.
- **Mais rápido e mais leve:** trocar de rádio não espera mais o disco, a próxima música entra quase na hora e o mod trabalha menos enquanto você dirige.
- **Cada carro com seu som:** carro velho e moto com som de caixinha, SUV e picape com grave, esportivo com som limpo. Carro muito amassado treme o alto-falante.
- **Vento e raio:** em moto e conversível o vento cobre a música conforme a velocidade; na tempestade o rádio estala.
- **Imersão:** a rua fica abafada por uns segundos ao sair da balada, a chuva forte esvazia a rua aos poucos (fora das missões), e a música de uma noite marcante pode voltar dias depois. **`E`** no `F3` liga e desliga esses efeitos.

---

## Novidades da v0.7.7 — Clima com História, Músicas Conhecidas e Som do Carro

- **Baladas:** acabou o corte seco no meio da música, e quase todas tocam até o fim.
- **Músicas:** as conhecidas ficam espalhadas o tempo todo, e o mod lembra o que você já ouviu, mesmo depois de fechar o jogo.
- **Clima:** cada dia tem uma história, o céu muda um passo de cada vez, a chuva avisa antes de cair e a música pode chamar a chuva. Missões ficam com o clima original.
- **Som do carro:** portas e porta-malas soltam som para o lado deles, e o som vai mais longe com o carro aberto.

> O **Pack Completo v0.7.0** de músicas **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.7.6 — Painel F3 Novo, Clima Mais Suave e DJ na Hora Certa

- **Painel `F3`:** letras e capas nítidas no tamanho da sua tela, abas mais claras e a fileira de rádios seguindo a aba do `Q`.
- **Clima:** o céu não muda mais de repente depois de dormir ou morrer, e o mar e o vento acompanham sem saltos.
- **DJ:** fala de chuva só com chuva e "boa noite" só de noite; se nada combina, a música segue.
- **Baladas:** cor firme a música toda, sem rádio ao vivo na boate, caixinha tocando a música inteira e `B` pedindo confirmação antes de remover.

> O **Pack Completo v0.7.0** de músicas **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.7.5 — Rádio Mais Estável

- **Batida do carro:** saíram o chiado e a engasgada. Se o rádio do jogo desligar sozinho na pancada, a música do mod continua.
- **Rádios ao vivo:** reconectam sozinhas, sem estalos e sem prender o processador ao trocar de estação.
- **Correções:** as 4 rádios escolhidas no `F3` não são mais trocadas pelo modo "Todas"; `Delete` funciona dentro da balada; `Ctrl+F3` devolve também o clima do jogo; erro de digitação em `world_radio.json` ou `clubs.json` não apaga mais suas edições.
- **Atualizador:** nunca troca uma versão nova por uma antiga, volta tudo se algo falhar no meio e não estraga mais o download do pack quando o Google Drive atinge o limite do dia.

> O **Pack Completo v0.7.0** de músicas **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.7.4 — Correção dos Cards Vazios no Menu F3

- **Todas as estações com capa em todas as páginas do `F3`:** corrigido o bug em que, ao rolar além da 4ª página, alguns ou todos os cards ficavam pretos/vazios. A janela de tiles no plugin (`compute_visible_tile_slots` em `audio-plugin/src/player.rs`) agora usa o passo real de **6 colunas (`GRID_COLS = 6`)** com slots estáveis (`pos % 12`).
- **Carregamento imediato e sem flash de capa antiga:** `luau/vicewaves.luau` agora prioriza o upload das capas visíveis na página atual, sincroniza a página assim que conecta (`last_sent_scroll_row = -1`) e valida `station_id` para não exibir brevemente a capa de outra estação ao pular páginas.

> O **Pack Completo v0.7.0** de músicas **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.7.3 — 29 Rádios Ao Vivo (Latinas, K-Pop, Clássicas & Variedades)

- **Catálogo expandido de 16 para 29 rádios ao vivo** testadas e verificadas via Radio Browser (`200 OK`, com `fallback_urls` e `radio_browser_uuid`): **FM O Dia (100.5)**, **Metropolitana FM (98.5)**, **Allzic Bossa Nova**, **Latina Reggaeton**, **Latina Salsa**, **Los 40 México**, **REYFM #kpop (320k)**, **SBS PopAsia**, **Your Classical Relax**, **WALM 2 Classical HD (320k)**, **I Love Chillhop (Lo-Fi 192k)**, **La Grosse Reggae (Dub 192k)**, **1.FM Blues Radio (256k)** e **La Grosse Metal (192k)**.
- **Roda do carro (modo Mundo) reordenada para máxima variedade:** as 16 vagas da roda trazem 1 estação de cada estilo, enquanto todas as **29** aparecem nas 6 colunas com rolagem no menu **F3**.
- **Atualização automática de `world_radio.json`:** quem atualizar da `v0.7.2` recebe automaticamente as novas estações sem perder edições ou estações desativadas.

> O **Pack Completo v0.7.0** de músicas **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.7.2 — Correção Definitiva das Capas na Roda de Rádio

- **Capas sempre visíveis em todos os modos da roda (`Q`):** corrigido o bug em que as capas das rádios modificadas desapareciam (mostrando capas originais do jogo / erro `out_of_memory`) ao alternar entre **4 Estações**, **Todas (Modificadas)**, **Original** e **Ao Vivo**.
- **16 slots fixos atualizados *in-place* (`vw_slot_1..16`):** as capas da roda agora são atualizadas diretamente na mesma vaga via `vise.gameui.picture_rgba` lendo do banco RGBA em memória compartilhada (`wheel_tiles` no `vicewaves_audio.asi`), respeitando o limite de 16 imagens do VISE sem depender de `picture_release` (com fallback automático para `picture_load`).
- **Troca limpa no `Q`, recarga no `F11` e ponte de memória:** cada troca no **`Q`** desvincula e limpa consistentemente todos os slots antes de montar o novo modo; o **`F11`** força a recarga das capas na roda; e `poll_memory_bridge` agora aceita até 6 chunks (`CHUNK_COUNT = 6`), igual ao plugin Rust.

> O **Pack Completo v0.7.0** de músicas **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.7.1 — Diretor Arquitetural de Luzes & Telões Dinâmicos na NINE1NINE

- **Diretor Arquitetural de Iluminação (`ClubLook`) + zero piscadas:** looks monocromáticos de imersão (*Tudo Verde Esmeralda*, *Tudo Vermelho Carmesim*, *Tudo Azul Turquesa*) e combinações limpas de 2 cores (*Esmeralda + Gelo*, *Safira + Violeta*, *Ciano + Magenta*, *Dourado + Carmesim VIP* e *Miku Assinatura* exclusivo em músicas reais da Miku), com crossfade suave de `2,5s` a cada música nova (`notify_club_track_changed`), pista firme com respiração suave no grave e entrada/bar com transição lenta de ~10s. Um relógio coerente de 1 snapshot/frame no thread principal elimina piscadas e conflitos de cores amarela/azul.
- **Motor nativo Bink 2 anti-freeze & troca dinâmica de clipes nos telões (`club_video=3/3`):** 3 hooks nativos (`BinkOpenWrapper2`, `bwMovie::Update`, `bwMovie::Decode`) corrigindo o congelamento das TVs laterais (`DN03B_CLB_1_SMALL.bk2`) e habilitando troca instantânea de capítulos em 30 FPS por música/estação (com suporte ao visual original `stock_club` do jogo e regra estrita para Miku tocar apenas em faixas reais da Miku).
- **Correção do envio de eventos `F8`/`F9` no VISE:** payload em tabela Lua + unwrap defensivo em Rust e remoção das luzes artificiais que brigavam com os holofotes reais.

> O **Pack Completo v0.7.0** de músicas **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.7.0 — Iluminação Automática na Balada, Telemetria de Batida & Pack v0.7.0

- **Holofotes volumétricos & coronas reais automáticos na NINE1NINE (`club_lights=7/7`):** 7 hooks nativos no motor de iluminação RAGE9 (`AddSceneLightCore`, `AddVolLight`, `LightVfx`, `AddRenderLight`, `PackGpuLight_0x80`, `PackGpuLight_0x200` e `Coronas::Register`) recolorindo **automaticamente** os feixes volumétricos dos *moving heads*, as estrelas de lente, as faixas de LED e os lustres em **8 zonas arquiteturais**. Tudo reage sozinho ao entrar na boate conforme o **horário do jogo** (*Day Lounge*, *Sunset Warmup*, *Prime Time*, *Late Afterhours*), o **estilo da estação tocando** (*Anime/Miku*, *Balada VIP/SubZero*, *Afterhours*, *Baile Funk*) e a **batida/drop real da música** — sem precisar apertar nenhum botão.
- **Telemetria real de batida (`vicewaves:beat`, ~30 Hz):** extração *lock-free* de sub-grave (`< 102 Hz`), agudos/pratos e pico de bumbo direto do DSP `ClubPA` para pulsar as luzes da balada no ritmo real da música.
- **NPCs da balada 100% originais:** `vicewaves_club_dancers.luau` foi permanentemente neutralizado (zero `CLEAR_PED_TASKS` / re-tasking), preservando a pista, fila e seguranças originais do jogo.
- **Documentação dos telões 30 FPS (`KB2n` `.bk2`):** playbook completo e becos sem saída já testados documentados em `docs/NINE1NINE_SCREENS_AND_LIGHTS_RESEARCH.md`.
- **Novo Pack Completo v0.7.0 (distribuído à parte, fora do GitHub):** **19 estações, 1.039 faixas, 153 vinhetas (4,76 GB)** — inclui **16 músicas novas** (`13_Anime` +9, `09_Balada_VIP` +4, `03_SubZero_140` +1, `04_Afterhours` +1, `18_Sinfonia_do_Abismo` +1), **29 faixas da `02_Rewind_80_90` editadas** (sem cenas faladas de videoclipe), **112 novas vinhetas Broadcast FM v2** em 14 estações (`0` vinhetas em `09_Balada_VIP`; `12_MPBrazil` e `16_Samba_e_Pagode` intactas) e remoção automática de **82 arquivos antigos** via `_removidos.txt`.
- **Estabilidade de testes:** serialização dos testes `ClubPA` no `audio-plugin` (`cargo test` 100% determinístico).

> Também inclui todas as correções de **v0.6.1** (recuperação rápida de áudio após batida de carro, *ducking* imediato em ligações, capas ao vivo na roda e Auto-DJ de balada) e **v0.6.2** (preservação dos dançarinos na pista).

---

## Novidades da v0.6.0 — Rádios Ao Vivo do Mundo

- **Rádios Ao Vivo de verdade dentro do GTA VI:** novo motor de streaming HTTP/ICY em tempo real direto no plugin em Rust (`symphonia` MP3/AAC/OGG + playlists `.pls`/`.m3u` + fallback automático por UUID do Radio Browser). O áudio ao vivo passa por todo o DSP 3D do mod: carro, caixinha de som da casa, fones, balada, pausa automática no mapa e *ducking* em diálogos/cutscenes — com **nivelamento de volume automático (AGC)**, exibição do **nome da música ao vivo (ICY)** e **chiado FM suave** ao sintonizar ou reconectar.
- **16 estações curadas (Brasil, Miami/Vice City e Mundo):** criadas automaticamente na primeira abertura em `scripts\vicewaves_stations\world_radio.json` (totalmente editável — ative, desative ou adicione suas rádios favoritas!). Qualquer `station.ini` também aceita `stream_url`, `fallback_url` e `radio_browser_uuid`.
- **Novo 4º modo na tecla `Q` + aba `Ao Vivo` no `F3`:** aperte **`Q`** (com o `F3` aberto) para alternar a roda nativa do carro entre **`4 Estações` → `Todas` → `Original` → `Ao Vivo`**. No painel `F3`, todas as estações ao vivo aparecem na aba dedicada **`Ao Vivo`** com selo **`● AO VIVO`**.
- **Capas neutras de estúdio & correção de texturas na roda:** todas as rádios ao vivo ganharam capas minimalistas em estilo estúdio (fundo grafite fosco, anéis de transmissão, frequência/sigla em destaque, selo de região e nome da estação na roda do carro e no `F3`). Também foi corrigida a liberação automática de texturas (`picture_release`) ao alternar modos na tecla `Q` ou trocar slots, evitando que capas antigas ocupem a memória da roda e exibam ícones originais.

> O **Pack Completo v0.4.9** de músicas **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.5.3 (Correção)

- **Céu sem piscar nas transições de clima:** removido o spam de `MISC::SET_CURR_WEATHER_STATE(..., true)` (20x/s durante transições e a cada 3s depois). Agora o clima usa **uma única chamada** à transição nativa em C++ (`MISC::SET_WEATHER_TYPE`), deixando o motor do GTA VI interpolar céu, nuvens volumétricas e exposição suavemente frame a frame.
- **Caixinha externa da balada mais alta e com maior alcance:** hook no 7º call site verificado de `SetVoiceVolumeDb` (`0x01F74F57`, `vtable[0xA8]` de `VT_RVA_DYNAMIC_PROP`), aplicando **`+9.0 dB`** (teto seguro em `+12.0 dB`) nas caixas externas das boates (`NINE1NINE` / `Jack of Hearts`), preservando 100% do som, EQ, efeito de caixa e oclusão 3D originais do jogo (com mute estrito `-144 dB` ao entrar na pista).
- **NPCs da balada 100% originais por padrão:** o script de dançarinos/emotes (`vicewaves_club_dancers.luau`) agora vem desativado por padrão (`enabled = false`, zero chamadas em NPCs), mantendo o comportamento original do jogo até nova reformulação (`F7` opcional para teste).

> O **Pack Completo v0.4.9** de músicas **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.5.2 (Correção)

- **Caixinha externa da balada corrigida (separada da pista interna):** o PA da balada (`NINE1NINE` etc.) agora fica restrito ao interior (`door_range = 0.0`) e não invade mais a rua nem cala a caixa externa. Um novo observador nativo de emissores estáticos/props do mundo toca a caixinha de fora com **estação/música diferente da pista**, usando o **mesmo efeito físico de caixinha (`SmallSpeaker`) da casa do Jason**, atenuação 3D ao se aproximar e sem vinhetas de DJ.
- **Rádio Broadcast FM v2 e isolamento de DJs:** *Vocal-Pocket EQ* (`900–3600 Hz`) com respiração orgânica da música nas pausas do locutor, isolamento do elenco de DJs por estação dedicada e bloqueio de vinhetas em caixinhas externas/portáteis.

> O **Pack Completo v0.4.9** de músicas **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.5.1 (Correção)

- **Pausa automática ao abrir o Start / Mapa:** watchdog nativo no `vicewaves_audio.asi` (detecta quando o GTA VI suspende a VM de scripts) + checagem de `GET_FRAME_TIME` no Luau. Pausa na hora música, crossfade da balada, vinheta do DJ e rádio de carros vizinhos, e retoma do exato segundo ao fechar o mapa (o `F3` continua funcionando normal).
- **Clima Vivo de Leonida v2 (`F6` à prova de cliques repetidos):** apertar `F6` várias vezes só muda a prévia no badge com barra de confirmação de `1,4 s` (incluindo opção **`CLIMA AUTO`**) — zero engasgos ou estalos nas ondas. Acopla 4 camadas físicas suaves (céu duplo, oceano 1 grau por vez, vento e poças que secam devagar pós-chuva), evolução orgânica por horário e detecção de sono/*Wasted*.
- **Caixinha externa da balada (NINE1NINE):** `door_range` ampliado para `40 m`, som mais alto (`0.68–1.04`) e limpo na calçada perto da caixa de tripé.

> O **Pack Completo v0.4.9** de músicas **não mudou** nesta atualização — não precisa baixar de novo!

---

## Novidades da v0.5.0

- **Balada renovada (`Club PA v2`):** sub-grave mono coerente (`< 102 Hz`), presença cristalina de pista (`> 4,5 kHz`), reverb limpo sem embolar, transição de entrada/corredor realista (`door_range = 31,5 m` na NINE1NINE), caixinha externa de tripé aberta e limpa na rua, proteção para boates fechadas e crossfade dual-deck contínuo entre músicas.
- **Dançarinos da pista por gênero (opcional com VI-Emotes):** novo script `vicewaves_club_dancers.luau` com 48 danças curadas, desaceleradas para o ritmo da balada e **separadas por gênero** (`PED::IS_PED_MALE`: 13 femininas, 15 masculinas e 20 unissex), ciclo humano de dança/descanso, sem tocar música embutida do emote e com atalho **`F7`** para ligar/desligar. (Sem VI-Emotes instalado, fica inativo sem erro.)
- **Caixinha de som / rádio físico + oclusão real de paredes:** DSP dedicado de alto-falante pequeno, abafamento realista por `room_key` de cômodo e correção do bug em que ronco/fala em outro quarto interferia na caixinha.
- **Clima dinâmico contínuo (`F6`):** mistura suave entre dois climas ao mesmo tempo (`SET_CURR_WEATHER_STATE`) com episódios longos e realistas, além de ícone discreto de clima acima do minimapa que acompanha a visibilidade do HUD.
- **Imersão de rádio e chamadas:** engasgada com chiado FM em batidas fortes, redução imediata de volume ao atender ligação, filtro limpo de diálogos/NPCs na balada e pausa automática em cutscenes e *Wasted*.
- **Áudio 3D e painel `F3`:** pan 3D equilibrado nos dois ouvidos, debounce no `F3` e correção de tela preta/piscada em 4K e com DLSS Frame Generation (`frame_gen_compat = off` no `vise.ini` para VISE v0.9.1+).

> O **Pack Completo v0.4.9** de músicas **não mudou** nesta versão — quem já tem o Pack v0.4.9 não precisa baixar os 4,7 GB novamente.

---

## Novidades da v0.4.7

- **Ligar e desligar o mod sem abrir nada:** `Ctrl + F3` (no controle, segure `LB` e aperte `D-Pad Baixo`). Desligado, a roda volta 100% ao original (nomes, capas e rádios do jogo); ligado, tudo do mod volta na hora. Também dá pelo botão **VICEWAVES LIGADO/DESLIGADO** no `F3` (tecla `L`).
- **F3 novo:** capa grande da rádio tocando, uma fileira de estações, botão claro de liga/desliga e **DJ falando ou calado** (tecla `D`).
- **Música nunca mais presa baixinha:** o jogo às vezes deixa ligado o aviso de "conversa" ou "cena" sem ninguém falar; agora a rádio só abaixa quando alguém fala de verdade.
- **Ligação no celular:** a música vira só um fundo enquanto alguém fala, e volta sozinha depois.
- **Volume mais forte:** a rádio do mod ficou uns 3 dB mais alta, para não sumir no barulho do carro.
- **Som 3D mais real:** o som de fora vem de onde está (carro, caixinha) e abafa atrás de paredes e carros.
- **Rádio dos outros carros:** perto de carros com o motor ligado, dá para ouvir baixinho a rádio deles, abafada, como de verdade (nunca por baixo da sua rádio).
- **Perseguição e batida:** em fuga a rádio puxa músicas mais pesadas, e numa batida forte o som dá uma engasgada rápida.
- **Nova estação: Tapa no Pandeiro** (Samba e Pagode), no lugar da antiga Samba & Pagode: 40 músicas, uma por artista, com 10 vinhetas próprias e capa nova.
- **Nova estação: Nitro FM** (corrida, drift e phonk): Tokyo Drift, Bandoleros, Danza Kuduro, Act A Fool, Rap do Silva, Riders On The Storm e mais, com capa própria.
- **Quase 200 músicas novas** espalhadas pelas rádios (Chuva & Madrugada ganhou 47, CD-R 2000, Baile da Rua com rap nacional, Modo Foco, MPBrazil e outras), e músicas que estavam na rádio errada foram para o lugar certo.
- **Brasilidades FM** com 6 vinhetas.

> As músicas novas vêm no **Pack Completo v0.4.7** (distribuído à parte).

---

## Novidades da v0.4.6

- **Boate mais estável:** ao escolher qual rádio do jogo seguir para o som e a dança da balada, o mod agora sempre prefere a rádio do próprio jogo. Antes, se uma rádio do mod aparecesse primeiro na lista, ele podia ficar preso nela.
- **Pack com a versão certa:** o gerador do Pack Completo exige a versão, para nunca mais sair um pack com o número errado.
- O pack de músicas não mudou: quem já tem o v0.4.5 não precisa baixar de novo.

## Novidades da v0.4.5

- **Todas as rádios na roda do carro:** antes só 4 apareciam na roda nativa (`L1`/`R1`); agora estão todas, com capa e nome da música, e a rádio original do jogo some direito.
- **A rádio reage à cidade:** eventos da rua e o foco do jogo mudam o som (atalho `L3 + R3`).
- **Conversa no carro:** quando alguém fala no carro, a rádio abaixa e o DJ fica quieto.
- **DJ mais natural:** ele reage como locutor de verdade, só fala com o rádio tocando e não repete as mesmas falas quando você reabre o jogo.
- **Vinheta de salto corrigida:** não dispara mais com o carro parado.
- **Missões sem bug de som:** a balada não fica mais em silêncio total no meio de missão, e o DJ não solta vinheta durante diálogo ou missão.
- **Rede de segurança do áudio:** se o som do mod travar por 3 segundos, o jogo volta sozinho para o áudio original.
- **Tecla `M` no `F3` (Boate em missão):** escolha se a boate toca o som original do jogo durante missões ou as rádios do mod.
- **Música gancho:** ao sintonizar uma rádio pela primeira vez, ela abre com um hit conhecido (pasta `hits/` de cada estação) e as menos conhecidas ficam para depois.
- **Rádios brasileiras reorganizadas:** Brasilidades FM vira **Rock Nacional**; Forró & Sertanejo virou duas rádios (**Sertanejo** e **Forró**), e chegou a **Samba & Pagode**.
- **Capas novas** em 11 estações.

> As músicas novas vêm no **Pack Completo v0.4.5** (distribuído à parte).

---

## Novidades da v0.4.4

- **Diretor de Vinhetas por Contexto (salto, pouso e batida):** depois de um salto de rampa o DJ espera o carro pousar (e a câmera lenta acabar) para comentar, e um pouso pesado não dispara mais vinheta de batida por engano.
- **Anime FM (`13_Anime`) + painel `F3` paginado** para 13 ou mais estações.
- **Balada sem vinhetas:** nas pistas das boates (`ClubPA`) o set toca contínuo, sem falas entre as faixas.
- **Anti-repetição de vinhetas:** cada estação gira todas as vinhetas antes de repetir, com intervalo mínimo de 7 minutos por vinheta.

---

## Novidades da v0.4.1

- **Estabilidade & Trocas Rápidas:** corrigido bug em que trocas muito rápidas no painel `F3` (estação, música ou slots `[1..4]`) ou seeks perto do final de certos MP3s podiam travar a thread de áudio; adicionada proteção contra pânicos de decodificação/WASAPI, agrupamento de comandos rápidos e reinício automático de segurança do motor.

---

## Novidades da v0.4.0

- **DJ Dinâmico Contextual Cinematográfico:** o mod lê ao vivo hora do jogo, chuva, velocidade do veículo, polícia (procurado), direção e boate para escolher automaticamente a vinheta certa na pasta `vinhetas\<contexto>\`, com cooldown natural e proteção anti-repetição.
- **Entrada ao Vivo + Música Anunciada (`__NomeDaMusica`):** vinhetas contextuais podem entrar ao vivo durante uma viagem abaixando suavemente o som por baixo da voz e — se o nome do arquivo terminar com `__NomeDaMusica` — engatar exatamente aquela faixa no fade-in!
- **Podcast Cinematográfico:** suporte a `vinhetas\abertura\` (ao iniciar episódio do `0:00`) e `vinhetas\encerramento\` (entre episódios) com transição suave e sem jamais cortar o meio do episódio ao pausar/retomar.
- **Base da v0.3.1 incluída:** crossfade dual-deck de vinhetas, instalador e atualizador 1-Clique, rotação inteligente sem repetir artista, baladas v2 e tela limpa.

---

## Deu Problema? Solução Rápida

| Problema | Como resolver |
| --- | --- |
| **Windows mostrou tela azul *"O Windows protegeu o computador"* (SmartScreen)** | Clique em **"Mais informações"** → **"Executar assim mesmo"**. Isso acontece porque o `.bat` foi baixado da internet e não tem assinatura paga. |
| **No LMB o rádio toca, mas o `F3` não abre** | Feche o jogo, abra `bin\vise.ini` e deixe `frame_gen_compat = off` e `enable_overlay = true` embaixo de `[vise]` (o `Instalar_ViceWaves.bat` já faz isso). |
| **Apertei `F3` no jogo e não abriu nada** | 1) Confira se o **VISE v0.5.0+** (`vise_core.dll`) está instalado na pasta do VODKA.<br>2) Abra o arquivo `vise.ini` na pasta do VODKA e confirme que está escrito `enable_overlay = true`.<br>3) Veja se o arquivo `plugins\vicewaves_audio.asi` está na pasta `plugins\`. |
| **Erro de *"arquivo em uso"* ou *"Acesso negado"* ao instalar/atualizar** | O GTA VI (`vodka.exe`) ainda está aberto. Feche o jogo completamente (se precisar, confira no Gerenciador de Tarefas) e rode o `.bat` de novo. |
| **Estação aparece no `F3`, mas diz pasta vazia** | Coloque os áudios (`.mp3`, `.wav`, `.flac`, `.ogg`, `.m4a`) dentro da pasta da estação em `scripts\vicewaves_stations\Nome_Da_Estacao\` e aperte **`F11`** no `F3`. |
| **Quero desligar o mod sem apagar minhas músicas** | Aperte **`F3`** → **`F4`** dentro do jogo, ou rode `tools\toggle-vicewaves.ps1` fora do jogo. |

---

## Controles Completos (Zero Conflito com `F5`–`F10` do VODKA)

| Ação | Teclado | Controle (Xbox / PS) |
| --- | --- | --- |
| Abrir / fechar painel ViceWaves | **`F3`** (`Backspace` p/ fechar) | **`LB + D-Pad Cima`** (`B` / `O` p/ fechar) |
| Navegar entre as estações | **Setas** | **D-Pad** |
| Colocar estação no carro `[1..4]` *(F3 aberto)* | **`F`** ou **`1`** / **`2`** / **`3`** / **`4`** | **`RS`** / **`View`** |
| Tocar / pausar estação selecionada | **`Enter`** | **`A`** / **`X`** |
| Play / Pause rápido *(mesmo com painel fechado)* | **`F2`** | **`Y`** / **`Triângulo`** |
| Próxima / anterior faixa | **`PageUp` / `PageDown`** | **`RB` / `LB`** *(com F3)* |
| Avançar / voltar 15s (Podcasts) | **`End` / `Home`** | — |
| Volume `-` / `+` | **`-` / `=`** | **`LT` / `RT`** |
| Parar ViceWaves (volta à rádio do jogo) | **`Delete`** | **`X`** / **`Quadrado`** |
| Ligar / desligar mod *(com F3 aberto)* | **`F4`** | — |
| Marcar / desmarcar Balada 3D *(a pé, F3 aberto)* | **`B`** | — |
| Ligar / desligar Caixinha 3D *(a pé, F3 aberto)* | **`C`** | — |
| Modo Só no Carro vs. Fone Portátil *(F3 aberto)* | **`F12`** | — |
| Trocar categoria *(F3 aberto)* | **`Q` / `E` / `Tab`** | **`LB` / `RB`** (`L1` / `R1`) |
| Recarregar músicas / packs / `clubs.json` *(F3 aberto)* | **`F11`** | — |

---

## Para Desenvolvedores (Compilar do Código-Fonte)

Requer Rust (`cargo`, target `x86_64-pc-windows-msvc`):

```powershell
cd audio-plugin
cargo test
cargo build --release
cd ..
.\tools\build-release.ps1 -Version 0.8.1
```

## Licença

Licenciado sob a **MIT License** — consulte [LICENSE](LICENSE). Nenhum arquivo do jogo ou áudio protegido por direitos autorais é distribuído neste repositório.
