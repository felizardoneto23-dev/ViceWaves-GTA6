# ViceWaves — Porta Nativa Linux (PengVIn + VISE)

Esta pasta contém a ponte nativa Linux do **ViceWaves** para o **PengVIn** (usando `pengvin-mod` e `vise-bridge`).

## Instalar ou atualizar (1 comando)

Com o jogo fechado, rode no terminal:

```sh
curl -sSfL https://raw.githubusercontent.com/felizardoneto23-dev/ViceWaves-GTA6/main/instalar-linux.sh | bash
```

O instalador:
- compila o plugin nativo `libvicewaves_pengvin.so` usando o próprio SDK do seu PengVIn;
- copia os scripts Luau (`vicewaves.luau`, `smart_trunk.luau`, etc.) sem apagar suas músicas, `clubs.json` ou histórico;
- ativa `vicewaves = true` no PengVIn;
- opcionalmente baixa e instala o **Pack Completo** se encontrar um `pack-manifest.json` na pasta atual ou em `~/Downloads` (ou com `--pack /caminho/pack-manifest.json`).

## Pré-requisito: VISE

No launcher do **PengVIn**, abra **Mods → Explorar**, procure por **VISE**, instale e deixe ativado.

## Controles no jogo

- **`F3`** (ou **`LB + D-Pad Cima`** no controle): abre a grade de rádios
- **`Tab`** (ou **`D-Pad Cima`**) dentro do `F3`: alterna para **Extras & Mods** (Clima Vivo `K`, Céu Fechado `N`, Sem Calor `H`, Rádio no Mapa `P`, Entrada Variada `T`, Imersão & Grave `E`, Smart Trunk `U`)
- **`F6`** / **`Shift + F6`**: clima / hora do dia
- **`F11`** dentro do `F3`: recarrega estações e músicas
- **`Insert`** (ou **`RB + D-Pad Esquerda`**): menu do VISE

## Notas técnicas

- O motor de áudio (`rodio` / `cpal` / `symphonia` nativo no PipeWire/ALSA), a UI TrueType no HUD (`on_hud`), as estações, os podcasts, as vinhetas e o **Smart Trunk v1.1.0** rodam nativamente no Linux.
- Hooks exclusivos de Windows x64 (`native_meta.rs`) são desativados automaticamente no Linux sem afetar a estabilidade.
- As estações ficam em `~/.local/share/PengVIn/mods/vicewaves/scripts/vicewaves_stations/`.
