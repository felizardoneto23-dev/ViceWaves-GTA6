# AGENTS.md - ViceWaves (guia para qualquer IA que mexer neste projeto)

Leia este arquivo inteiro antes de mudar codigo, gerar release, mexer no pack ou na pasta do jogo.
Ele descreve a estrutura real e o procedimento de cada atualizacao. Se algo aqui ficar desatualizado, corrija este arquivo no mesmo commit.

## REGRA DO AUTOR: atualizar TODOS os textos a cada versao

Uma versao so esta pronta quando **todo texto que cita versao, numeros ou estacoes** foi atualizado junto, sem o autor precisar pedir de novo:
- notas da release no GitHub (todos os commits desde a ultima tag, nao so metade) e `README.md`;
- `dist\pack-manifest.json` com `url` preenchido;
- Discord: post novo em #atualizacoes, aviso em #anuncios, **editar a mensagem fixada do #baixar-packs** (versao, faixas, vinhetas, GB, SHA-256, nomes das estacoes, link do botao), postar o `pack-manifest.json` em #baixar-packs, e corrigir mensagens antigas que ainda mostram numeros velhos;
- conferir #baixar-mod e #como-instalar.
Antes de dizer "pronto", leia as mensagens de todos os canais e procure a versao/os numeros antigos. O pack fica no Google Drive no mesmo arquivo (`1gnXp4AyMHFCEzguYgL6tuOCTXi1kM2BD`), substituido a cada versao.

## O que e o ViceWaves

Mod de radio para GTA VI (build 1.0.2.1) rodando no VODKA ou no LMB (LarpMoreBetter) com o VISE v0.5.0+.
No LMB a "pasta do jogo" e a `bin` (ao lado do `larp.exe`) e o `vise.ini` precisa de `frame_gen_compat = off`, senao o radio toca mas o F3 nao aparece.
O `Atualizar_ViceWaves.bat` nao pode mudar nem um byte: os jogadores antigos rodam ele enquanto ele e trocado.
E uma experiencia de radio curada pelo autor, com uma lista fixa de estacoes. Nao propor "packs escolhidos pelo jogador" nem importador de musicas do jogador.

## As duas pecas (nunca confundir)

| Peca | Arquivo | Tamanho | Onde e publicada | O que contem |
|---|---|---|---|---|
| **Mod** (programa) | `dist\ViceWaves-v<versao>-windows-x64.zip` | ~14 MB | GitHub Releases `felizardoneto23-dev/ViceWaves-GTA6` | plugin `.asi`, scripts `.luau`, instalador, atualizador |
| **Pack Completo** (musicas) | `dist\ViceWaves-Pack-Completo-v<versao>.zip` | ~5,4 GB | **fora do GitHub**, distribuido a parte (link no Discord) | todas as estacoes, musicas, capas, vinhetas e `clubs.json` |

O `Atualizar_ViceWaves.bat` atualiza **so o Mod**. Musica nova so chega instalando o Pack novo.

## Caminhos exatos

- **Repositorio (fonte):** `C:\Users\feliz\.gemini\antigravity\scratch\ViceWaves` (remoto `origin` = `https://github.com/felizardoneto23-dev/ViceWaves-GTA6.git`, branch `main`)
- **Pasta do jogo (VODKA):** `C:\Jogos_C\GTA_VI_Vodka` (ao lado do `vodka.exe`)

### Onde o Mod instala, dentro da pasta do jogo

| Arquivo no jogo | Vem de (no zip do Mod) |
|---|---|
| `plugins\vicewaves_audio.asi` | `dist\plugins\vicewaves_audio.asi` (compilado de `audio-plugin\`, Rust) |
| `scripts\vicewaves.luau` | `luau\vicewaves.luau` |
| `scripts\vicewaves_club_dancers.luau` | `luau\vicewaves_club_dancers.luau` |
| `scripts\lib\vicewaves_bridge.luau` | `luau\lib\vicewaves_bridge.luau` |
| `scripts\vicewaves_updater.ps1` | `tools\update-vicewaves.ps1` |
| `Atualizar_ViceWaves.bat` | `Atualizar_ViceWaves.bat` |
| `vicewaves-version.txt` | versao instalada (o atualizador compara com a tag da ultima release) |

O instalador tambem liga `enable_overlay = true` no `vise.ini`.

### Onde o Pack instala

`C:\Jogos_C\GTA_VI_Vodka\scripts\vicewaves_stations\`
- uma pasta por estacao, numerada: `01_CDR_2000`, `02_Rewind_80_90`, `03_SubZero_140`, ... (cada uma com musicas, capa e `hits\`)
- `clubs.json` (baladas)
- pastas que comecam com `.` (ex.: `.preview_vinhetas`) sao de trabalho e **nao entram** no pack
- arquivos `.vicewaves_state.json` sao estado local e **nao entram** no pack

**Esta pasta do jogo e a fonte do Pack**: `tools\build-pack.py` le dela e empacota. Mudou musica/capa/estacao? Mude aqui.

### Arquivos do jogo que NAO sao do ViceWaves (nao mexer)

`vodka.exe`, `vodka-launcher.exe`, `vise_core.dll`, `xinput1_4.dll`, `ViceHook.dll`, `plugins\vise-*.asi`, `RTXMFG-*`, `mfg\`, `streamline\`, `data\`.
Backups antigos do mod ficam em `vicewaves_backup_*` e `*.antes-*.bak`: so apagar com OK do usuario.

## Procedimento de atualizacao (sempre igual)

Regra de ouro: **o jogo (`vodka.exe`) tem que estar fechado** para instalar ou atualizar. Confira com `Get-Process vodka`.

1. **Codigo pronto e testado no jogo.** Faca backup do `.asi`/`.luau` do jogo antes de testar (`*.antes-<motivo>.bak`).
2. **Versao:** troque `version` em `audio-plugin\Cargo.toml` (o plugin mostra essa no log; rode `cargo build` para atualizar o `Cargo.lock`), a linha `ViceWaves v... carregado!` no fim de `luau\vicewaves.luau`, e `0.4.x` pela nova em `tools\build-release.ps1` (`$Version`), no `README.md` (badge e nomes do zip) e escreva `dist\RELEASE_NOTES_<versao>.md` (mesmo formato das anteriores).
3. **Mod:** `powershell -File tools\build-release.ps1 -Version <versao>`
   roda `cargo test` + `cargo build --release`, monta `dist\ViceWaves-v<versao>-windows-x64\`, gera o zip e reescreve `dist\SHA256SUMS.txt`.
4. **Pack (so se mudou musica/capa/vinheta/estacao):** `python tools\build-pack.py --version <versao>`
   **Sempre passe `--version`**: o padrao do script ainda e `0.4.2`.
   Gera `dist\ViceWaves-Pack-Completo-v<versao>.zip`, o `.sha256.txt` e atualiza `dist\pack-manifest.json` (versao, sha256, contagem de estacoes/musicas/vinhetas).
5. **Commit e push** no `main` (`chore(release): v<versao> ...`). A pasta `dist\` inteira fica fora do git (`.gitignore`), inclusive as notas: elas so existem neste PC.
6. **Publicar a release** (precisa de OK do usuario, e publico):
   `powershell -File tools\build-release.ps1 -Version <versao> -Publish`
   cria a tag `v<versao>` e a release com o zip do Mod + `SHA256SUMS.txt` e as notas do `RELEASE_NOTES_<versao>.md`.
   **`Atualizar_ViceWaves.bat` nao pode mudar nem 1 byte:** ele roda enquanto o atualizador antigo do jogador copia o novo por cima, e o cmd continua lendo no meio do arquivo novo. O `tools/testar-atualizador.ps1` (roda no Actions antes de publicar) confere isso, o instalador, o atualizador e o pack.
   Confira depois: `gh release list -R felizardoneto23-dev/ViceWaves-GTA6 -L 3` (a nova tem que estar como `Latest`).
   **Sem release publicada, o `Atualizar_ViceWaves.bat` continua entregando a versao anterior** (commit e tag sozinhos nao bastam).
   **Ou pelo GitHub Actions, sem usar o PC do autor:** ponha as notas em `docs/releases/<versao>.md` (e o aviso em `docs/releases/<versao>.discord.json`) e acione `.github/workflows/publicar.yml` com a versao. Sem marcar `publicar` ele so testa e compila; com `publicar` cria a tag e a release (mesmo OK do usuario). `discord` so funciona se o autor tiver criado o segredo `DISCORD_BOT_TOKEN` no repositorio.
7. **Pack:** suba o zip do Pack onde ele e distribuido (link https direto) e confira o SHA-256 com o `.sha256.txt`.
   Preencha `url` (e `page`, se houver) no `dist\pack-manifest.json`: com `url` vazio o atualizador recusa o manifesto.
   Esse `pack-manifest.json` vai **anexado no post do Discord** (nunca no GitHub, por direitos autorais).
   O jogador poe o arquivo na pasta do jogo (ao lado do `vodka.exe`) e roda `Atualizar_ViceWaves.bat`: o `tools\update-vicewaves.ps1` baixa o pack (retomavel), confere tamanho e SHA-256, extrai em `scripts\vicewaves_stations\` sem sobrescrever o `clubs.json` e grava `.pack_version`.
8. **Atualizar o jogo do autor:** jogo fechado, duplo clique em `C:\Jogos_C\GTA_VI_Vodka\Atualizar_ViceWaves.bat`; confira `vicewaves-version.txt`.
9. **Discord (bot "ViceWaves Setup", servidor ViceWaves Official):** use `tools\post-discord.ps1`.
   O token fica SO em `%USERPROFILE%\.vicewaves\discord-bot-token.txt` (nunca no repositorio, nunca no chat).
   Mensagens sao JSON da API do Discord em `dist\discord_*.json` (veja os da 0.4.5 como modelo). Sempre rode com `-Previa` e mostre ao usuario antes de postar.
   - `#atualizacoes`: post novo com todas as novidades (`dist\discord_<versao>.json`).
   - `#anuncios`: aviso curto apontando para #atualizacoes (`dist\discord_anuncio_<versao>.json`).
   - `#baixar-packs`: **editar** a mensagem fixada `1582455536727888133` (`-Editar`) com versao, faixas, vinhetas, tamanho, SHA-256, estacoes e o link do pack no botao; postar o `pack-manifest.json` como anexo.
   - Pelo Actions (`.github/workflows/discord.yml`): posta `docs/discord/*.json` ou edita mensagens antigas (`conferir-edicao`, depois `editar`) com `tools/editar-discord.py`, sem perder banner, botao e anexo. A versao do `pack-manifest.json` e a do PACK: so muda quando o pack muda (senao todo mundo baixa 5,39 GB de novo).
   - `#baixar-mod` e `#como-instalar`: so mudar se o jeito de instalar mudar.

## Modelo do texto do Discord

Preencha a partir do `dist\RELEASE_NOTES_<versao>.md` e do `dist\pack-manifest.json`. Linguagem simples, de jogador.

```
**ViceWaves v<versao> saiu!**

**Novidades**
- <novidade 1>
- <novidade 2>
- <novidade 3>

**Ja tem o mod?** Feche o jogo e de duplo clique em `Atualizar_ViceWaves.bat` (na pasta do jogo, ao lado do `vodka.exe`). Suas musicas ficam intactas.

**Primeira vez?** Baixe `ViceWaves-v<versao>-windows-x64.zip` em https://github.com/felizardoneto23-dev/ViceWaves-GTA6/releases/latest , extraia e de duplo clique em `Instalar_ViceWaves.bat`.

**Musicas (Pack Completo v<versao_do_pack>)**: <N> estacoes, <N> musicas, <N> vinhetas, <tamanho> GB.
Baixe o `pack-manifest.json` anexado nesta mensagem, coloque na pasta do jogo (ao lado do `vodka.exe`) e de duplo clique em `Atualizar_ViceWaves.bat`: ele baixa as musicas sozinho e confere tudo.
Download manual: <link do pack>
<Se o pack nao mudou nesta versao, escreva: "O pack de musicas nao mudou, nao precisa baixar de novo.">

No jogo: **F3** (ou **LB + D-Pad Cima**) abre a grade de radios.
```

## Teloes e luzes da boate NINE1NINE (nota rapida)

Guia completo (passo a passo, headers Bink 2, mapa de zonas, armadilhas ja descartadas e offsets): **[docs/NINE1NINE_SCREENS_AND_LIGHTS_RESEARCH.md](docs/NINE1NINE_SCREENS_AND_LIGHTS_RESEARCH.md)**.

- **Luzes volumetricas e coronas reais (`club_lights=7/7`, `audio-plugin/src/native_meta.rs`):** confirmado ao vivo na NINE1NINE (`x in -705..-664, y in 470..522, z in 0.5..16`). Hooks: `AddSceneLightCore (0x00228860)`, `AddVolLight (0x02123442)`, `LightVfx (0x01061C11)`, `AddRenderLight (0x00329A70)`, `PackGpuLight_0x80 (0x002E72C0)`, `PackGpuLight_0x200 (0x002E7620, light em rdx!)`, e `Coronas::Register (0x050E9100, 14 args)`.
- **Offsets `CLightSource` (`0x3D0` B):** `+0x00` pos, `+0x10` RGB vec3, `+0x44` intensity (`scale_intensity=false` nos packers GPU!), `+0x7C` flags, `+0x80` flags2, `+0x84` ltype (`1`=Point, `2`=Spot/beam, `4`=LED strip), `+0x308` `VolumeOuterColour` (`u32 0xAABBGGRR`, preservar alpha).
- **Nao tentar de novo:** hookar so `AddSceneLight (0x002264D0)`, luzes gerenciadas de Photo Mode (`_ADD_MANAGED_LIGHT`, trava o `vodka.exe`), ou `_SET_LIGHTS_COLOR_FOR_ENTITY` em 256 objetos.

- **Onde ficam os 4 videos reais (zero arquivo original modificado):** `C:\Jogos_C\GTA_VI_Vodka\mods\common\movies\set_dressing\` via `vise-vfs.asi` (`plugins\vise-vfs.ini`). **Nao** usar `mods\movies\` nem `mods\platform\movies\`.
- **Anti-freeze + troca dinamica de clipes por musica/estacao (`club_video=3/3`, `audio-plugin/src/native_meta.rs`):** hooks em `BinkOpenWrapper2 (0x0442EFE0, 16 B)`, `bwMovie::Update (0x0442F340, 14 B preserva RFLAGS)` e `bwMovie::Decode (0x002EF0E0, 19 B)`. Offsets `bwMovie`: `+0x50` `HBINK`, `+0x1c4` state (`9`), `+0x1c7` `m_isPlaying`, `+0x1c9` `m_wantLoop`, `+0x1e4` `m_reachedEnd`, `+0x1e5` `m_isLooping`, `+0x1e8` `m_requestedGotoFrame` (1-based); `BINK`: `+0x08` `Frames`, `+0x10` `FrameNum` (1-based), `+0x11c` `Paused`. Reels multi-capitulo `.bk2` (6 capitulos incluindo `stock_club` original do GTA VI no Frame 1!) + `vicewaves_club_clips.json` (gerados localmente por `tools\build_club_reels.py`, nunca commitar). **Diretor Arquitetural (`ClubLook`):** looks monocromaticos (`AllEmerald`, `AllCrimson`, `AllTurquoise`) + splits 2 cores (`EmeraldIceSplit`, `SapphireVioletSplit`, `CyanMagentaSplit`, `GoldCrimsonVip`, `MikuSignature` **exclusivo** em faixas reais da Miku), pista firme, entrada com drift suave (~10s) e crossfade de `2.5s` a cada musica nova (`notify_club_track_changed()`).
- **Arquivos e resolucoes exatas (30 FPS, `KB2n`, flags `0x1`, mudo `-an`):** `DN03B_CLB_1_MAIN.bk2` (`2048x1024`), `DN03B_CLB_1_DJ.bk2` (`2048x512`), `DN03B_CLB_1_SMALL.bk2` (`512x384`, reduzir brilho por causa do HDR/bloom), `DN03B_CLB_1_OUTSIDE.bk2` (`2048x512`).
- **Receita rapida:** `ffmpeg` para `.avi` MJPEG (`-an -r 30 -c:v mjpeg -q:v 2`, usando `format=gbrp` ao misturar overlays/nevoa para nao puxar pro magenta) -> `tools\radtools\unpacked\radvideo64.exe binkc <in>.avi <out>.bk2 /o /#` -> reiniciar o jogo 1 vez.
- **O que NAO repetir:** paineis 3D flutuantes (`mods/stream/addon/*.zdr` + `.dgtex`), sprites por nome de texto no `rt_id = 35` (`"commonmenu"`), ou misturas em YUV.
- **Luzes e batida ao vivo:** `vicewaves_audio.asi` emite `vicewaves:beat` (~30 Hz, `bass`/`air`/`beat` no modo `ClubPA`); `luau/vicewaves_telao_scanner.luau` controla o diretor nativo `ClubLook` via `vicewaves:club_lights` (zero luzes artificiais `DRAW_LIGHT_WITH_RANGE`). `luau/vicewaves_club_dancers.luau` fica neutralizado (stub de 6 linhas) preservando os NPCs originais.

## Historico rapido

- v0.4.4: ultima release publicada em 16/12/2026.
- v0.4.5: commit `4d73eac` no `main` e zips em `dist\` (Mod 14 MB, Pack 3,9 GB com 17 estacoes, 616 musicas, 109 vinhetas). Em 17/12/2026 **ainda sem tag e sem release**.
- v0.5.0: Club PA v2, caixinha fisica + oclusao por `room_key`, clima duplo continuo (`F6`) + badge discreto, chiado FM em batida, ducking imediato de ligacao/cutscene/Wasted, pan 3D equilibrado e `vicewaves_club_dancers.luau` (48 dancas separadas por genero, `F7`, opcional com VI-Emotes). Pack v0.4.9 inalterado (19 estacoes, 1.027 musicas, 119 vinhetas, 4,7 GB).
- v0.5.1 (correcao): watchdog nativo de pausa ao abrir Start/Mapa (`GAME_TICK_SUSPEND_MS = 350`) + `GET_FRAME_TIME`, Clima Vivo v2 (`F6` spam-proof 1,4s + `CLIMA AUTO` + ceu/oceano/vento/pocas + deteccao de sono/Wasted) e caixinha externa NINE1NINE (`door_range = 40.0`). Pack v0.4.9 inalterado.
- v0.5.2 (correcao): separacao definitiva entre PA interno da balada (`door_range = 0.0`) e caixinha externa estatica (`ObservedWorldEmitter` nas 4 vtables nativas de emissores estaticos/props -> `SmallSpeaker` com estacao diferente da pista, atenuacao 3D e zero vinhetas), alem de Broadcast FM v2 (`Vocal-Pocket EQ` + pause swell) e isolamento de elenco de DJs por estacao dedicada. Pack v0.4.9 inalterado.
- v0.5.3 (correcao): fim das piscadas no ceu (`MISC::SET_WEATHER_TYPE` unico em vez de spam de `SET_CURR_WEATHER_STATE`), reforco de `+9.0 dB` (teto `+12.0 dB`) nas caixinhas externas originais das boates (`0x01F74F57`, `NINE1NINE`/`Jack of Hearts`) mantendo efeito/EQ/oclusao originais, e `vicewaves_club_dancers.luau` desativado por padrao (`enabled = false`, NPCs 100% originais). Pack v0.4.9 inalterado.
- v0.6.0: **Radios Ao Vivo do Mundo** (`stream.rs` HTTP/ICY + `symphonia` MP3/AAC/OGG + `.pls`/`.m3u` + fallback Radio Browser UUID + AGC ao vivo + chiado FM suave na sintonia/reconexao, integrado ao DSP 3D completo), **16 estacoes curadas** (Brasil, Miami/Vice City e Mundo) semeadas em `world_radio.json` (editavel; `station.ini` tambem aceita `stream_url`), ciclo de 4 modos na tecla `Q` (`4 Estacoes -> Todas -> Original -> Ao Vivo`) + aba `Ao Vivo` no `F3` (`CHUNK_COUNT = 6`), **capas neutras de estudio** na roda e no `F3`, e correcao de `picture_release` para liberar texturas antigas da roda ao trocar modos no `Q` ou substituir slots. Pack v0.4.9 inalterado.
- v0.6.1 (correcao): corrige `clamp` -> `math.clamp` em `state.veh_openness` (que travava `poll_game_state` em carros comuns deixando a musica presa em `auto_paused` apos batidas/pausas e bloqueando o glitch de batida/efeitos de tunel), adiciona **ducking imediato em ligacoes de celular** via `vise.gameui.phone.call_state()` (`6%` ao atender / `35%` ao tocar em radios ao vivo e offline), melhora troca de capas ao vivo no `Q` (re-release pos-frame + retry automatico em `out_of_memory`), e inclui **Auto-DJ Club Mix** (limite `2:50`, Bass-Swap `8s`, Smart Cue-In e alternancia `2x2` Hits Intl <-> Funk BR nas boates de pista) + telemetria acustica nativa de emissores do mundo. Pack v0.4.9 inalterado.
- v0.6.2 (correcao): corrige bug nos **dancadores da balada (`F7`)** onde `TASK::CLEAR_PED_TASKS` fazia NPCs da pista abandonarem a boate ao descansar ou desligar — agora `return_to_calm_club_groove` mantem os NPCs em groove calmo nativo na pista (`stand_dance_techno_low` / `stand_dance_hiphop_low`). Pack v0.4.9 inalterado.
- Pesquisa binaria de audio RAGE `1.0.2.1` (vtables, ring buffer `voice` em `0x051729D0`, EQ parametrico de 2 bandas, `IS_COLLISION_MARKED_OUTSIDE`, `GET_INTERIOR_FROM_PRIMARY_VIEW`, `IS_RADIO_RETUNING`, 6 modos acusticos): ver [docs/RAGE_AUDIO_1021_RESEARCH.md](docs/RAGE_AUDIO_1021_RESEARCH.md).
- Pesquisa pos-`v0.6.2` dos teloes e luzes da NINE1NINE (`vise-vfs` `.bk2` `KB2n` 30 FPS em `mods/common/movies/set_dressing/`, RenderTarget TV `rt_id = 35`, telemetria de batida `vicewaves:beat` ~30 Hz em `audio-plugin/src/lib.rs` + `player.rs`, `luau/vicewaves_telao_scanner.luau` e `luau/vicewaves_club_dancers.luau` neutralizado em stub de 6 linhas preservando NPCs originais): ver [docs/NINE1NINE_SCREENS_AND_LIGHTS_RESEARCH.md](docs/NINE1NINE_SCREENS_AND_LIGHTS_RESEARCH.md).
- v0.7.0: release publicada com iluminacao automatica da NINE1NINE (`club_lights=7/7`), telemetria de batida `vicewaves:beat`, NPCs da balada 100% originais e novo **Pack Completo v0.7.0** (19 estacoes, 1.039 musicas, 153 vinhetas, 4,76 GB).
- v0.7.1: **Diretor Arquitetural de Iluminacao (`ClubLook`)** com looks monocromaticos (*Tudo Verde/Vermelho/Turquesa*) e splits limpos de 2 cores, crossfade de `2,5s` por musica (`notify_club_track_changed`), pista firme + entrada dinamica suave (~10s), relogio coerente de 1 snapshot/frame (zero piscadas/conflito amarelo-azul), **motor nativo Bink 2 anti-freeze & troca dinamica de clipes (`club_video=3/3`)** com `stock_club` e regra estrita para Miku apenas em faixas reais da Miku, correcao do envio de eventos `F8`/`F9` (tabela Lua + unwrap defensivo em Rust) e remocao das luzes artificiais `DRAW_LIGHT_WITH_RANGE`. Pack v0.7.0 inalterado.
- v0.7.2 (correcao): **correcao definitiva das capas na roda de radio (`Q`)** nos modos *Original*, *4 Estacoes*, *Todas (Modificadas)* e *Ao Vivo* — `audio-plugin` agora expoe `WHEEL_TILE_BANK` (`wheel_tiles`, 64 slots RGBA8 `236x236` em memoria compartilhada) e `luau/vicewaves.luau` atualiza 16 vagas fixas (`vw_slot_1..16`) **in-place** via `vise.gameui.picture_rgba` sem depender de `picture_release` (evitando `out_of_memory` na tabela fixa de 16 imagens do VISE, com fallback `picture_load`). Inclui desvinculo/limpeza completa a cada troca no `Q`, recarga automatica das capas no `F11` e ajuste de `chunks > 4` para `chunks > 6` em `poll_memory_bridge`. Pack v0.7.0 inalterado.
- v0.7.3: **29 radios ao vivo** (Brasil Pop/Hits com FM O Dia e Metropolitana, Latinas, K-Pop & Asia, Classicas, Lo-Fi, Reggae/Dub, Blues e Metal) com roda do carro (modo Mundo) reordenada para 16 estilos distintos e atualizacao automatica de `world_radio.json`. Pack v0.7.0 inalterado.
- v0.7.4 (correcao): **corrige cards vazios no menu `F3` acima da 4a pagina** (`scroll_row >= 4`). `audio-plugin/src/player.rs` substitui `compute_visible_tile_window` (passo antigo de 4 colunas) por `compute_visible_tile_slots` (`GRID_COLS = 6`, slots estaveis `pos % max_slots`), e `luau/vicewaves.luau` prioriza o upload dos tiles visiveis, envia `scroll_row` ao conectar (`last_sent_scroll_row = -1`) e valida `station_id` para evitar flash de capa antiga ao pular paginas. Pack v0.7.0 inalterado.
- v0.7.5 (robustez, publicada em 22/12/2026): thread de radio ao vivo nao gira mais a 100% de CPU ao trocar de estacao (`StoppableReader` nao usa `Interrupted`), sem estalos/canais trocados no ao vivo, saida de audio perdida se recupera tambem no ao vivo, arquivos JSON do jogador com backup `.invalido.bak` e gravacao atomica, faixa ilegivel marcada uma vez so no cache de energia, Delete funciona dentro da balada, desligar o mod devolve o clima, modo `todas` com lista propria (`wheel_slots_todas`), scan do telao em `Ctrl+F9`, sonda de radios escondidas so com `debug_sonda`. **Batida do carro nao altera mais o som** (removidos chiado, engasgo e comentario do DJ; nao recolocar) e o radio do jogo que desliga sozinho na pancada nao para mais a musica (`Guard.hold_radio`). Atualizador: nao rebaixa versao, troca os arquivos com volta automatica se um falhar (`Install-FileSet`), confere `vodka.exe` na pasta, GitHub fora do ar nao impede o pack, download mais rapido e pagina de limite do Google Drive nao fica mais no `.part` do pack.
- v0.7.6 (correcao, publicada em 22/12/2026): **clima sem saltos** — depois de dormir/Wasted troca com a tela preta ou em `JUMP_MORPH_SECS = 40`, `F6` durante uma transicao curta espera ela acabar (`Wx.queued`/`Wx.sky_left`), mar/vento e ciclo automatico partem do clima que ja esta no ceu (`Wx.live_preset`), e o mesmo clima nao e pedido de novo (`Wx.sky_is`). **DJ na hora certa:** sem fala que combine o DJ fica quieto (saiu o fallback que pegava qualquer uma), momento `LateNight` (23h-4h) e leitura de chuva/madrugada no nome do arquivo (`add_moment_from_words`), `ChaseEscaped` na hora ou nunca, fala interrompida ao sair do carro nao continua. **F3 redesenhado:** imagens no tamanho exato da tela (`set_ui_scale` com `scale`+`tile`; `ui_px` no Luau e `scaled` no Rust fazem a mesma conta), sem o aviso permanente `vicewaves_ui_1x_v2.txt`; envio de 640 KB por quadro; a fileira segue a aba do `Q` (`stations_shown_in_mode` = `visible_stations`); avisos visiveis com o F3 aberto. **Baladas:** no 2x2 a faixa pode vir de outra estacao, entao a musica no ar e `playing_track` (estacao dona + arquivo), nunca `active_station_idx` + `track_index`; luz/telao em `sync_club_visuals`; `auto_dj_rules` (podcast nunca mixa, corte de 2:50 so na pista e na Balada); calmo/agitado confirmado por 8 s (`settle_club_calm`); mod desligado = `club_effective_mode()` 0; `B` duas vezes remove. Previa sem abrir o jogo: `VICEWAVES_PREVIEW_DIR=/tmp/f3 cargo test --lib previa_do_painel -- --ignored`. Pack v0.7.0 inalterado.
- v0.7.7: **clima v3** (`Wx`: roteiro do dia `Wx.DAYS`, um degrau por vez com `Wx.next_step`, confirmacao pelo `GET_CURR_WEATHER_STATE`, `Wx.listen` = musica chama chuva), **rodizio** (`audio-plugin/src/rotation.rs`: diario `.vicewaves_ouvidas.json`, etiquetas em `acervo_tags.txt` so com hashes), **som do carro por porta** (`Guard.car_mouths`) e fim do corte seco na troca de repertorio da boate (`can_mix_into`). `luau/vicewaves.luau` passou a usar tabs: o limite do VISE e 262144 bytes.
- v0.7.8: leitor de musica proprio (`decode.rs`: M4A abre; FLAC, OGG e MP3 variavel pulam no ponto exato; o som decodificado e identico ao do rodio, que fica de reserva); troca de estacao toca antes de gravar o `.vicewaves_state.json` (`save_now`); `Guard.ask`/`Guard.doors` juntam perguntas repetidas ao jogo; `Coefs` guarda os filtros; som por tipo de carro (`Guard.VOICES`), lataria e vento (`car_wear`), raio (`radio_zap`), batida (`car_crash`), `memories.rs` (musica daquela noite), ouvido de balada e rua na chuva. `[E]` no F3 desliga. Testes: `python3 ferramentas/imersao/teste.py <luau>`.

## 0.8.0: grave que se sente, boletim, agenda e regioes (nota rapida)
- **Grave:** `player.rs` (`Feel`) conta as pancadas na saida pronta da musica, so com `action=feel on=true`; `lib.rs` manda `vicewaves:kick {n,s}` (uma mensagem por pancada). No Luau, `Guard.feel_step` faz o controle tremer (`PAD::SET_CONTROL_SHAKE`) e a luz do carro piscar. **Nunca mais de 2 piscadas por segundo** (epilepsia). `Guard.lights_back` devolve os farois em qualquer interrupcao e ao descarregar.
- **`SET_VEHICLE_LIGHTS` nao serve para piscar:** nesta versao do jogo ele so aceita 1 e 2 e nao ha como voltar ao automatico. Por isso o farol usa `_SET_VEHICLE_LIGHTS_FORCED_OFF`.
- **Boletim:** falas em `audio-plugin/boletim/*.ogg` (voz livre Kokoro, `ferramentas/boletim/gravar.py`), dentro do plugin; ele as escreve em `vicewaves_stations/.boletim`. As horas de `Wx.TALK` tem que existir em `Wx.DAYS` (o teste confere). Nao toca em podcast, ao vivo, foco, classica e nas radios com elenco proprio.
- **Agenda:** `Guard.NIGHTS`. Ordem: missao, horario do `clubs.json` marcado para o dia, agenda, horarios gerais, rodizio. Icone oficial de boate: `BLIP_STYLE_ACTIVITY_NIGHTCLUB` (`0xDCE5CDF5`).
- **Regioes:** `audio-plugin/src/regions.rs`, caixas no mapa com as radios de cada lugar (70% dos carros).

## 0.8.2: Clima Vivo (13 `am_*`), Ceu Fechado, Sem Calor, Radio no Mapa, Entrada Variada e Vodka Continued
- **`audio-plugin/src/native_meta.rs`:** `storm_sky` (sem hooks de codigo, self-check em `RVA_WX_TYPES = 0x0AB4_5E80` -> nuvens fechadas de `am_hurricane` em chuva/tempestades + precipitacao em `am_thunder_storm`, restauravel em `OFF`/`uninstall`) e `no_heat_haze` (hook 5B em `0x017B_DFB2`, trampolim `+2688`, restauravel em `uninstall`).
- **`audio-plugin/src/player.rs`:** `SetMenuMusic` (`keep_playing_in_menu`/`menu_duck_active`, mantem radio suave `0.42`/`0.45` no mapa/pausa) e `SetWeatherFx`.
- **`luau/vicewaves.luau`:** todos os 13 climas reais `am_*` (mantendo `Wx.DAYS`/`Wx.TALK`/`Wx.CHAIN`), `Shift+F6` hora rapida, restauracao pos-missao, Entrada Variada atras da tela preta de loading/fade-in, e teclas no `F3`: **`P`** (Radio no Mapa/Pausa), **`N`** (Ceu Fechado na Chuva), **`H`** (Sem Distorcao de Calor), **`T`** (Entrada Variada). Mantido abaixo de `262144` bytes (VISE hard limit).
- **Instalador e atualizador:** reconhecem `vodka-continued.exe` (Vodka Continued) alem de `vodka.exe` e `larp.exe` (`LMB`). `Atualizar_ViceWaves.bat` intocado.
- **Pack Completo v0.8.2:** `20` pastas (`01..19` + `_smart`), **1.178 musicas**, **153 vinhetas**, **5,39 GB** (`5783861786` bytes, SHA-256 `c2d83b5510d96f2379dbcf6dd5d5bfdcb57bc43afa768a8d1b2d0eebda387b6f`). Nova estacao **`19_Rock_FM` (Rock FM, +101 musicas)** + **+38 musicas** em 9 estacoes (`17_Nitro_FM` +9, `06_Baile_da_Rua` +8, `03_SubZero_140` +4, `09_Balada_VIP` +4, `15_Forro` +4, `13_Anime` +3, `01_CDR_2000` +2, `05_Brasilidades_FM` +2 e `11_Chuva_e_Madrugada` +2). Removidos 4 `.wav` de teste que estavam em `tools/pack-removidos.txt`. `tools/build-pack.py` agora tambem reconhece `vodka-continued.exe` / `vodka-continued`.

## 0.8.3: secao Extras & Mods no F3 + Smart Trunk v1.1.0
- **Secao `Extras & Mods` dentro do `F3` (`Tab` / `DPAD_UP`):** `ui_render.rs` (`EXTRAS_ITEMS`, `render_extra_card`, pill `[Tab] Extras & Mods` no cabecalho de Radio, aba ativa rosa no cabecalho de Extras), `bridge.rs` (`EG=` com `tile_surface_gen(0..7)`), `player.rs` (`f3_section`, `extras_idx` e estados em `SetUiState` / `coalesce_cmd_batch` / `sync_ui_surfaces`). Sete modulos: `K` Clima Vivo, `N` Ceu Fechado, `H` Sem Calor, `P` Radio no Mapa, `T` Entrada Variada, `E` Imersao & Grave e `U` Smart Trunk (`Manual`/`Automatico`/`Desligado`).
- **Smart Trunk `v1.1.0` (`luau/smart_trunk.luau`, MIT):** integrado com guarda VISE `1.0.0+` e ponte `vicewaves:smart_trunk` <-> `smart_trunk:state` (desligado no F3 esconde o prompt e interrompe o scan). Creditos em `THIRD_PARTY_LICENSES.md`. Pack Completo `v0.8.2` inalterado.

## 0.8.4: Suporte nativo ao Linux (PengVIn + VISE)
- **`pengvin/` (`src/lib.rs`, `mod.toml`, `README.md`) + `instalar-linux.sh`:** instalador/atualizador Linux de 1 comando (funciona via `curl ... | bash` ou local com `--repo`/`--pack`/`--no-pack`). Gera o crate ponte `vicewaves-pengvin` em `~/.cache/vicewaves-pengvin/build` apontando para o SDK do PengVIn do jogador (`~/.local/share/PengVIn/current/source`), compila `libvicewaves_pengvin.so`, instala scripts sem tocar em musicas/`clubs.json`/estado, ativa `vicewaves = true` em `state.toml` e tambem baixa/verifica o Pack Completo via `pack-manifest.json` (`~/Downloads` ou `--pack`).
- **Fix do F3 no Linux (`Guard.hud_canvas_upload` em `luau/vicewaves.luau`):** no port do VISE para PengVIn, `luau_create_canvas`/`luau_update_canvas` exigem `frame_surface(ctx)` dentro de `vise.ui.on_hud`. O script detecta automaticamente a falha no `on_tick`, reaproveita o buffer copiado e passa todos os uploads (incluindo os cards de `Extras & Mods`) para `on_hud` sem afetar o Windows.
- **Discord:** `tools/criar-canal-discord.py` + opcoes `conferir-canal`/`criar-canal` em `.github/workflows/discord.yml` (idempotente, herda categoria e permissoes de um canal de referencia) e `parent=` no `tools/revisar-discord.py`. Pack Completo `v0.8.2` inalterado.

## 0.8.6: clima em missao, F6 rapido e CNF 2.0
- **Clima em missao (`Wx.mission_ok`, `Wx.ask_t`, `Wx.mission_tick`):** em missao o primeiro `F6` so pergunta (7 s), o segundo confirma e abre a escolha. So a escolha do jogador roda ali: roteiro do dia, musica e limites continuam parados. `AUTO` ou nao escolher devolve o clima ao jogo; missao nova pergunta de novo.
- **`vicewaves.luau` esta com ~261 KB de 262.144 bytes.** Acima disso o VISE recusa o script inteiro. Confira o tamanho antes de cada envio; o proximo bloco grande precisa ir para outro arquivo.
- **Capas do carrossel (`WHEEL_PICTURE_NAME_FIX`):** o nome da imagem nem sempre e o da radio: `radio_kaleidoscope`, `radio_leonida_jazz` (vaga 11) e `radio_worldwide_fm` (vaga 21). Com o nome errado o `picture_bind` aceita e o logo original continua na tela. No modo `todas` as radios `club = true` com musica entram no fim da lista.
- **CNF 2.0:** o jogo fica em `cnf-<versao>\bin\cnf.exe`; `Find-PastaDoJogo` entra nela sozinho. O CNF troca a trava dos scripts em `+0x4B40` e o VISE ate a 1.2.6 recusa isso (PR letilav0/VISE#782): sem o suporte, roda, capas e celular ficam desligados.
- **Radios ao vivo:** o leitor AAC do symphonia 0.5 so aceita `FF F1`; `AdtsFixReader` (`stream.rs`) converte `FF F9`/CRC. Sem isso Metropolitana, PopAsia e outras FMs ficam so no chiado. Falhas vao ao `vise.log` como `ViceWaves ao vivo:`. Ao trocar enderecos, rode `.github/workflows/radios.yml`, que toca todas com o decodificador do mod (ffmpeg aceita fluxos que o mod recusa). Sao 44; FM com locutor entra em `world_radio::has_host`.

## 0.8.5: Roda de 22 estacoes com capas simultaneas (`pic_binds=3/3`), Tequila Native e Velvet Cabaret
- **Fim do teto de 16 capas na roda (`pic_binds=3/3` em `audio-plugin/src/native_meta.rs` + `player.rs` + `luau/vicewaves.luau`):** o pool `picture_rgba` do VISE suporta 64 texturas, mas a tabela `picture_bind` (`[rbp + 0x31520]`) cabe so 16 pares. O `vicewaves_audio.asi` agora encadeia 3 hooks atomicos por ponteiro na frente dos detours de imagem do VISE (`RVA_UI_PIC_RESOLVE = 0x0403_7A10` `+0x12`, `RVA_UI_PIC_GATE1 = 0x013B_8A20` `+0x19`, `RVA_UI_PIC_GATE2 = 0x015B_E960` `+0x11`, suportando tanto o stub mid-prologue `FF 25 00 00 00 00` quanto o relay de 2 saltos do Tequila) com tabela lock-free de 64 pares (`pic_binds` em `SetWheelMeta`), permitindo exibir todas as **17..22 capas simultaneamente** nos modos `Todas` e `Ao Vivo`.
- **22 vagas continuas + `active_hash` (`luau/vicewaves.luau`):** identificadas `slot 11 = radio_leonida_jazz_radio` (`0x0D1D1DEF`) e `slot 21 = radio_wwfm` (`0xACBC6409`), fechando o buraco da `LJR` no meio da roda (`WHEEL_SLOT_ORDER` com 22 slots, `WHEEL_HASHES` com 24, legenda do F3 em `ui_render.rs` atualizada para `22`). Corrigido vazamento de titulo/artista para vagas nao sintonizadas enviando `active_hash` via tabela `native_label` (mantendo `<= 199/200` registradores locais e `< 262.144` bytes).
- **Suporte ao Tequila Native (`stations.rs`, `install-vicewaves.ps1`, `update-vicewaves.ps1`) + Velvet Cabaret:** `resolve_stations_dir` sobe para a pasta pai quando o executavel roda em `native\tequila.exe`; instalador e atualizador reconhecem `tequila.exe` (`Atualizar_ViceWaves.bat` intocado). Adicionados looks `VelvetRoseSplit` / `VelvetVioletRose` (`vibe = 5`) e migracao opcional `migrate_strip_clubs_to_velvet` quando `20_Velvet_VIP` estiver instalada. Pack Completo `v0.8.2` inalterado.
- **Som de carro do jogo** (`audio-plugin/src/carros.rs`, modo acustico 6): o plugin le a fonte de radio de cada carro perto do jogador (`action=car_ears`) e manda `vicewaves:cars` (ate 8 carros, 10x por segundo). No Luau: `Guard.car_at`, `Guard.car_gain`, `Guard.game_gain` (curva exata do jogo) e `game_neighbor`. Sem esses dados volta o jeito antigo. Cada som tem o seu caminho: caixinha (modo 2), bares e rua (3 e 4), balada (1) nao passam por aqui. Contas e prova em `docs/RAGE_AUDIO_1021_RESEARCH.md`.
- `vicewaves.luau` esta com 258 KB; o limite do VISE e 262 KB. O proximo bloco grande precisa ir para outro arquivo.
- **Radio de cada carro:** da rua sai so radio que esta na roda, no ponto do relogio dela (`advance_radio_clock`). `vicewaves:cars` leva `k`/`s` (carro e radio que tocam na rua); `Guard.heard` guarda por carro e `Guard.same_radio` passa o carro para ela na entrada (`AUDIO::_CHANGE_ENTITY_RADIO_STATION`), nunca em missao. Se o jogo recusar, vale a do mod ate a roda girar.
- **Som dentro do carro:** `Guard.voices` (`[V]`, salvo em `som_por_carro`) vem desligado = limpo como o jogo. O modo acustico 0 sem numeros nao corta nada.
- **Posicao de entidade na memoria e compactada** (`x + i16[+0x7C]*32`, `y + i16[+0x7E]*32`). Ler so x/y deixou a leitura dos carros morta no primeiro teste no jogo (23/12/2026). O registro agora diz: `ViceWaves carros (resumo)` e `ViceWaves rua`.
- **Carro do jogador ouvido de fora:** `Guard.own_game = false`. O som do mod (portas, porta-malas) foi aprovado por ele no jogo; os numeros do jogo valem so para os carros dos outros.
- **v0.8.7, Ao Vivo:** `stream.rs` tem `AdtsFixReader` (radio que manda ADTS `FF F9` nunca era reconhecida pelo symphonia) e troca sozinho para o endereco reserva. As capas das 44 Ao Vivo ficam em `audio-plugin/assets/live/<id>.png` (236x236, paleta) e sao embutidas por `live_covers.rs`; **radio nova em `world_radio.rs` precisa da capa dela la** (o teste `toda_radio_ao_vivo_tem_capa` cobra). Nunca usar o logo oficial da radio. As capas de Brasilidades, MPBrazil e Tapa no Pandeiro sao de outro autor: nao mexer.
- **`ViceWaves vaga N` no `vise.log`:** anota a vaga a cada troca no carro; serve para descobrir em que ordem o jogo mostra as vagas no carrossel.
- **v0.8.7, rodizio em voltas (substitui as regras antigas de `rotation.rs`):** cada musica aparece uma vez por volta; primeiro as nunca ouvidas do diario, depois as ha mais tempo sem tocar (`AGE_BANDS`). Nao ha mais conhecida repetida antes da volta acabar nem "rara" pela metade. Clima, hora e calma so trocam musicas da mesma volta. Pular depois de 12 s conta como ouvida.
- **v0.8.7, outros mods nos Extras:** `mods.rs` lista os mods do jogador (catalogo `KNOWN` + qualquer `.luau` solto em `scripts/`, menos `vicewaves*` e `smart_trunk*`) e liga/desliga movendo para `.disabled` de `scripts/` e `plugins/`, o mesmo jeito do VISE Menu; nunca apaga nem substitui arquivo. Cartoes: os 7 do ViceWaves e depois `mod_cards`; so a pagina na tela (`EXTRAS_PER_PAGE` = 6) e pintada, nas superficies 0..6, e o Luau so mostra quando `EP` (pagina pintada) e igual a dele. Estado lido do disco so ao abrir a aba e ao ligar/desligar. Desenhos em `assets/extras/<id>.png` (440x184, paleta), abertos so na hora de pintar. Mod conhecido novo = uma entrada em `KNOWN` + um desenho. `.asi` carregado so sai da memoria ao reiniciar o jogo. **Mod que troca arquivos do jogo** (Realistic Guns: 47 `.awc` em `mods/audio/sfx`) lista eles em `game_files`: vao juntos para `mods/.disabled`, que o vise-vfs ignora; desligar so o script deixaria as armas mudas. `scripts: ""` = mod so de plugin (Hair Control). Nunca por arquivo de mod de terceiro neste repositorio.
