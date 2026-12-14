# ViceWaves — Custom Radio, Podcasts & 3D Nightclubs for GTA VI (VISE)

**ViceWaves** é um mod open-source para **GTA VI (build 1.0.2.1 / VODKA / VISE v0.5.0+)** que traz **suas próprias músicas, podcasts e áudio 3D de balada** para dentro do jogo — integrado à roda nativa de rádios do carro (`L1`/`R1`), caixinhas de som da casa e boates como a **NINE1NINE**.

> **1 pasta = 1 estação** (`cover.png`, músicas em MP3/WAV/OGG/FLAC/M4A, subpasta `hits/` para primeira fileira e `vinhetas/` para sua voz entre as faixas).

## Recursos (v0.2.0)

- **Roda nativa do carro + nomes reais ao vivo:** coloca 4 estações na barra `L1`/`R1` do GTA VI com capa customizada, **título e artista em tempo real** no HUD nativo, sem estragar rádios como Symphony FM ou Flash FM.
- **Troca de slots ao vivo dentro do jogo:** no menu `F3`, aperte **`1`**, **`2`**, **`3`** ou **`4`** sobre qualquer estação para colocá-la na hora no carro e na caixinha da casa (salva automaticamente!).
- **Relógio FM real + Modo Podcast:**
  - **`mode = radio`**: relógio contínuo em segundo plano (você troca de rádio ou sai do carro e a programação continua avançando), normalizador de volume estilo broadcast, corte de silêncio final e prioridade para `hits/`.
  - **`mode = podcast`**: ordem sequencial dos episódios salvando o **segundo exato** onde você parou.
- **Baladas 3D estilo AAA (`clubs.json`):** pré-configurado para a **NINE1NINE**, com modo **ClubPA** (sub-grave de pista, reverb estereofônico, oclusão por cômodo no banheiro/corredor e grave abafado na porta de fora), silenciando em `-144 dB` a música original da boate sem cortar vozes de NPCs ou animações de dança.
- **Ducking automático estilo Rockstar:** abaixa suavemente (`160 ms` ataque / `650 ms` retorno) quando **você** conversa, interage com NPCs ou entra em cutscene — ignorando conversas aleatórias da multidão.
- **Áudio espacial 3D no mundo:** som vazando de fora do carro estacionado (`26m`), caixinhas da casa respeitando o nível nativo *Baixo/Médio/Alto*, caixinha portátil (`F3 -> C`) e trava anti-vazamento na tela de loading.
- **100% compatível com DLSS Frame Generation e zero conflitos de teclas:** renderização de UI via *shared memory* + `vise.ui.canvas_*`, mantendo `F5`–`F10` do VODKA intactos.
- **Multi-player ready (bônus):** inclui o resource inicial compatível com **VI:MP** em `vimp-resource/vicewaves/`.
- **Zero arquivos protegidos por direitos autorais:** o repositório e a release trazem apenas código original, capas originais e pequenas demos sintéticas em `.wav`. Cada jogador coloca seus próprios áudios nas pastas.

## Requisitos

- Windows x64 + **VODKA** (ou runner compatível com **GTA VI 1.0.2.1**)
- **VISE v0.5.0+** instalado na pasta do jogo (com `enable_overlay = true` no `vise.ini`)

## Instalação rápida (1 clique)

1. Baixe e extraia **`ViceWaves-v0.2.0-windows-x64.zip`**.
2. **Feche o GTA VI (`vodka.exe`)** e execute no PowerShell:
   ```powershell
   .\tools\install-vicewaves.ps1 -Target "C:\Jogos_C\GTA_VI_Vodka"
   ```
3. Abra o jogo e aperte **`F3`** (ou **`LB + D-Pad Cima`** no controle).

## Pastas incluídas em `scripts\vicewaves_stations\`

- `01_CDR_2000` — Pop, Nu-Metal & R&B 2000–2009 (`Radio`)
- `02_Rewind_80_90` — Flashback 80s & 90s (`Radio`)
- `03_SubZero_140` — Dubstep, Riddim & Grave Pesado (`Radio`)
- `04_Afterhours` — House, Techno & Festival EDM (`Radio`)
- `05_Brasilidades_FM` — MPB, Rock Nacional & Pagode 90 (`Radio`)
- `06_Baile_da_Rua` — Funk, Trap BR & Paredão (`Radio`)
- `07_Modo_Foco` — Academia, BPM Alto & Hype (`Radio` + `vinhetas/`)
- `08_Estudio_Talk` — Episódios Longos & Novidades (`Podcast`, retoma no segundo exato)
- `09_Balada_VIP` — Pista VIP • Funk & Eletrônica 3D (`club = true`, toca automático na NINE1NINE)

Você pode criar novas pastas, subpastas `hits/` (músicas principais da primeira fila) ou `vinhetas/` e recarregar dentro do jogo com **`F11`**.

## Sistema de Packs Automáticos (`.zip` / `.vwpack`)

Quer compartilhar ou instalar packs de rádios da comunidade sem complicação?

- **Para instalar um pack:** basta jogar o arquivo `.zip` ou `.vwpack` dentro de `scripts\vicewaves_stations\` (ou em `scripts\vicewaves_stations\packs\`). Ao abrir o jogo — ou **ao vivo apertando `F11` dentro do `F3`** — o ViceWaves extrai com segurança (aceitando apenas áudios, capas, `station.ini` e `clubs.json`), atualiza as estações e move o arquivo processado para `.packs_installed/`.
- **Para exportar uma estação sua em `.vwpack`:**
  ```powershell
  .\tools\export-pack.ps1 -StationDir "C:\Jogos_C\GTA_VI_Vodka\scripts\vicewaves_stations\05_Brasilidades_FM"
  ```

## Controles (sem conflito com VODKA `F5`–`F10`)

| Ação | Teclado | Controle (Xbox / PS) |
| --- | --- | --- |
| Abrir / fechar grade | **`F3`** (`Backspace` p/ fechar) | **`LB + D-Pad Cima`** (`B` / `O` p/ fechar) |
| Navegar estações | **Setas** | **D-Pad** |
| Favoritar / colocar estação no carro *(abre modal visual com F3 aberto)* | **`F`** *(ou direto `1`–`4`)* | — |
| Tocar / pausar estação selecionada | **`Enter`** | **`A`** / **`X`** |
| Play / Pause rápido (mesmo fechado) | **`F2`** | **`Y`** / **`Triângulo`** |
| Próxima / anterior faixa | **`PageUp` / `PageDown`** | — |
| Avançar / voltar 15s (Podcasts) | **`End` / `Home`** | — |
| Volume - / + | **`-` / `=`** | **`LT` / `RT`** |
| Parar (volta ao rádio nativo) | **`Delete`** | **`X`** / **`Quadrado`** |
| Ativar / Desativar mod *(com F3 aberto)* | **`F4`** | — |
| Marcar / desmarcar Balada 3D *(com F3 aberto, a pé)* | **`B`** | — |
| Ligar / desligar Caixinha 3D *(com F3 aberto, a pé)* | **`C`** | — |
| Alternar Só no Carro / Fone Portátil *(com F3 aberto)* | **`F12`** | — |
| Trocar aba de categoria *(com F3 aberto)* | **`Q` / `E` / `Tab`** | **`LB` / `RB`** (`L1` / `R1`) |
| Recarregar pastas / `clubs.json` *(com F3 aberto)* | **`F11`** | — |

### Desativar ou reativar rapidamente fora do jogo

```powershell
.\tools\toggle-vicewaves.ps1 -GameDir "C:\Jogos_C\GTA_VI_Vodka"
```

## Compilar a partir do código-fonte

Requer Rust (`cargo`, alvo `x86_64-pc-windows-msvc`):

```powershell
cd audio-plugin
cargo test --lib
cargo build --release
cd ..
.\tools\build-release.ps1 -Version 0.2.0
```

## Licença

Licenciado sob a **MIT License** — consulte [LICENSE](LICENSE). Nenhum arquivo do jogo ou áudio protegido por direitos autorais é distribuído neste repositório.
