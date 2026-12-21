# GTA VI (`1.0.2.1`) NINE1NINE Club Screens, RenderTarget & Lighting Research

> **Interior:** NINE1NINE Nightclub (`interior_id = 217089`, `int_hash = 0x42D507EE`, `room_key = 199779901`)
> **Teleport (outside entrance):** `(-667.6, 471.5, 3.2)` (`Ctrl+F8` in `luau/vicewaves_telao_scanner.luau`)
> **Purpose:** Permanent reference of binary/runtime-verified video override pipelines, RenderTarget findings, beat telemetry, lighting controls, and NPC preservation rules for the NINE1NINE nightclub.

---

## 1. Native 30 FPS Bink 2 (`KB2n`) Screen Video Overrides (`vise-vfs.asi`)

Replacing the club screens via **loose VFS overrides** (zero stock `.rpf` files modified) works cleanly through `vise-vfs.asi` (`plugins/vise-vfs.ini` with `mods_dir = mods`, `allow_rpf_overrides = true`).

- **Verified VFS mount path:** `mods/common/movies/set_dressing/` (maps to `common:/movies/set_dressing/`).
- **Verified video format:** native **Bink 2 (`KB2n`)**, flags `0x1`, **30 FPS**, **silent (`-an`)** so video audio never collides with nightclub music.
- Confirmed in `vise.log` (`[vise-vfs] redirect common:/movies/set_dressing/DN03B_CLB_1_*.bk2`).

| File (`mods/common/movies/set_dressing/`) | Resolution | FPS / Format | Surface in NINE1NINE | Visual Notes |
| --- | --- | --- | --- | --- |
| `DN03B_CLB_1_MAIN.bk2` | `2048 x 1024` (2:1) | 30 FPS `KB2n`, silent | Giant curved LED wall behind the DJ booth | DJ silhouette covers the bottom ~15%; keep key visuals centered/upper and use dark neon haze so HDR bloom stays crisp |
| `DN03B_CLB_1_DJ.bk2` | `2048 x 512` (4:1) | 30 FPS `KB2n`, silent | Front LED strip on the DJ booth | Edge-to-edge panoramic strip; single centered video with cosine-feathered blurred fill avoids double-video seams or black bars |
| `DN03B_CLB_1_SMALL.bk2` | `512 x 384` (stretched to 16:9) | 30 FPS `KB2n`, silent | Side wall TVs inside the club | Strong HDR/bloom on the wall TV shader — reduce exposure (~60%) and keep dark backgrounds to prevent white blowout |
| `DN03B_CLB_1_OUTSIDE.bk2` | `2048 x 512` (4:1) | 30 FPS `KB2n`, silent | Outdoor entrance facade banner | Single edge-to-edge video loop (matching DJ strip layout) |

> **Repo hygiene:** Rendered custom `.bk2` videos (single-clip ~66 MB or multi-chapter reels ~146 MB), `mods/common/movies/set_dressing/vicewaves_club_clips.json`, and third-party/test tools (`tools/openrage/`, `tools/radtools/`, `tools/red_test/`, `tools/miku_bk2/`, `tools/donor/`, `tools/vise_prop_tools/`, `tools/build_club_reels.py`) MUST stay local and out of GitHub (copyright / repo size).

### Native Bink 2 Loop-Fix & Multi-Chapter Clip Engine (`club_video=3/3`, `audio-plugin/src/native_meta.rs`)
- **Why wall TVs (`DN03B_CLB_1_SMALL.bk2`) could stop/freeze instead of looping:**
  - `rage::bwMovie` only loops when `m_wantLoop (+0x1c9) == 1` and `m_isLooping (+0x1e5) == 1`; if either clears or `bink->Paused (+0x11c) != 0` or `m_reachedEnd (+0x1e4) == 1`, `bwMovie::Update` pauses or stops decoding at the last frame.
- **Verified 3-hook `game_scarlett_master.exe` (`1.0.2.1`, `COFF 0x6AF783D4`) pipeline:**
  | Hook | RVA | Patch Len | Purpose |
  | --- | --- | --- | --- |
  | `BinkOpenWrapper2` | `0x0442EFE0` | 16 B | Matches `DN03B_CLB_1_{MAIN,DJ,SMALL,OUTSIDE}` from `params+0x00`/`+0x100` and tracks `(bw_movie, HBINK, total_frames)` |
  | `bwMovie::Update` | `0x0442F340` | 14 B (`RFLAGS`-preserving) | Every frame on main thread: clears `m_reachedEnd (+0x1e4)`, forces `m_isPlaying (+0x1c7) = 1`, `m_wantLoop (+0x1c9) = 1`, and leaves `m_isLooping (+0x1e5) = 0` on recovery so vanilla code immediately calls `BinkSetWillLoop(bink, 1)` and `BinkPause(bink, 0)` |
  | `bwMovie::Decode` | `0x002EF0E0` | 19 B | On Bink's decode thread: keeps loop enabled and writes 1-based chapter seek targets into `m_requestedGotoFrame (+0x1e8)` (zero reload, zero black frame, zero VRAM spike!) |
- **Verified struct offsets:**
  - `bwMovie`: `+0x50` `HBINK`, `+0x1c4` `state` (`9` = active), `+0x1c7` `m_isPlaying`, `+0x1c9` `m_wantLoop`, `+0x1e4` `m_reachedEnd`, `+0x1e5` `m_isLooping`, `+0x1e8` `m_requestedGotoFrame` (`u32`, 1-based), `+0x208` `m_totalFrames`.
  - `BINK` (`HBINK`): `+0x08` `Frames` (`u32`), `+0x10` `FrameNum` (`u32`, 1-based), `+0x11c` `Paused` (`u32`).
- **Dynamic music/station/mode chapter switching (`mods/common/movies/set_dressing/vicewaves_club_clips.json`):**
  - Loaded on plugin startup (and via `{"reload_clips":true}` on `vicewaves:club_lights`). If absent, the hooks still keep single-clip `.bk2` movies looping smoothly forever.
  - Current 6-chapter silent `KB2n` reels (Chapter 1 = authentic vanilla GTA VI club visual extracted from `tools/donor/*.bk2` via `radvideo64 binkconv`; subsequent chapters separated by 3-frame hard cuts `1 white + 2 black` so `radvideo64` emits real keyframes, **`total_no_kf = 0`** across all 24 chapters):
    0. `stock_club` (Frame 1!) — authentic vanilla GTA VI NINE1NINE visual (also used on `F8` Mode `0` OFF and mixed in on non-Miku songs!)
    1. `anime_miku` — **strictly Miku tracks only** (`track_cue` in `1..=3` or `F8` Mode `2`)
    2. `anime_mesmerizer` — **strictly Miku tracks only** (`track_cue == 2` or `F8` Mode `2`)
    3. `vip_neon` — smooth procedural Emerald-Green + Electric-Blue laser & equalizer (2× slower, classy motion)
    4. `afterhours` — deep violet/cyan neon trio hologram
    5. `baile_funk` — smooth procedural Gold + Hot-Magenta + Crimson pulse & equalizer (downgraded to `stock_club` on slow/calm tracks!)
    - `anime_beam` aliases `anime_mesmerizer` (`DJ`/`OUTSIDE`) or `anime_miku` (`MAIN`/`SMALL`).
  - **Architectural Lighting Director (`ClubLook` in `native_meta.rs`):**
    - Monochrome immersion looks (`AllEmerald` *Tudo Verde*, `AllCrimson` *Tudo Vermelho*, `AllTurquoise` *Tudo Azul Turquesa*) + clean 2-color splits (`EmeraldIceSplit`, `SapphireVioletSplit`, `CyanMagentaSplit`, `GoldCrimsonVip`, and exclusive `MikuSignature`).
    - Inside the club (`LeftBeams`, `RightBeams`, `StageOverhead`, `StairsMezzanine`, `VipLeds`, `DancefloorFill`): rock-steady for the whole song (only gentle brightness breathing with bass).
    - Entrance & bar (`BarSignAndLobby`, `BarLeds`): slow, smooth ~10 s ambient color drift.
    - Every new club song (`notify_club_track_changed()` in `player.rs`) rotates looks cleanly with a **2.5 s `smoothstep` crossfade** inside `tick_club_light_clock`.
  - Logs screen opens, unpause/loop recoveries (first 3 per screen), and theme switches safely via `CLUB_VIDEO_LOG_QUEUE` drained on `on_tick`.

---

## 2. Wall TV RenderTarget Findings (`F9` Scanner)

- **Wall TV model:** `0xD7D2BDD6378113FE` (`rt_num = 1`, `rt_hash = 0xA9292050` / `2838032464`, **`rt_id = 35`**).
- Both scanned wall TVs expose the same shared `rt_id = 35`.
- Calling `HUD::_SKIP_DEFAULT_RENDER_TARGET_ON_ENTITY` with the exact 16-byte entity handle freezes/stops the stock loop on the TV.
- `GRAPHICS::_DRAW_SPRITE_WITH_UV` on GTA VI `1.0.2.1` (RAGE9) requires `u64` texture hashes (not GTA V text names like `"commonmenu"`), and the giant `MAIN` wall, `DJ` booth strip, and `OUTSIDE` banner have `rt_num = 0` (driven by the `.bk2` movies above instead).
- Therefore **`.bk2` overrides via `vise-vfs.asi`** are the preferred production pipeline for all 4 NINE1NINE surfaces (zero floating panels, zero NPC clipping, real LED matrix, bloom, and reflections).

---

## 3. Real-Time Club Beat Telemetry & Lighting Controls

### Audio Beat Telemetry (`audio-plugin/src/lib.rs` + `audio-plugin/src/player.rs`)
- In `ClubPA` mode (`target_mode == 1`), `SpatialSource` tracks sub-bass envelope (`norm_sub_mono`), air/high-hat envelope (`club_air_hi`), and kick transient spikes (`beat_pulse`) into lock-free atomics:
  - `LIVE_CLUB_BASS`, `LIVE_CLUB_AIR`, `LIVE_CLUB_BEAT` (normalized `0.0..=1.0`, packed as `f32::to_bits`).
- `on_tick` emits `vicewaves:beat` at ~30 Hz (every 2nd tick) as JSON:
  ```json
  {"bass":0.000,"air":0.000,"beat":0.000}
  ```
- Leaving `ClubPA` (`target_mode != 1`) or dropping `SpatialSource` resets `LIVE_CLUB_*` to `0.0` so lights fall back cleanly.

### Prototype Controller (`luau/vicewaves_telao_scanner.luau`)
- **`F8` (cycles 1 -> 2 -> 3 -> 4 -> 5 -> 6 -> 0 OFF):** emits `vicewaves:club_lights` (`{"mode":N,"hour":H}`) to `vicewaves_audio.asi`, controlling both the **real volumetric club lighting + lens coronas** (8 architectural zones) and ambient fill inside NINE1NINE (`interior_id == 217089`).
  - **`1` AUTO (Hora + Momento + Estação — padrão):**
    - Usa sempre a paleta da **estação ativa** primeiro (`13_Anime` = Miku Turquesa+Rosa+Ciano+Violeta, `09_Balada_VIP` = Verde+Azul VIP, `04_Afterhours` = Violeta+Turquesa, `06_Baile_da_Rua` = Dourado+Verde+Magenta) e aplica um leve matiz pelo horário (`06–17h` sky cyan 18%, `18–21h` violeta/magenta 18%, `22–01h` pura, `02–05h` violeta meia-noite 22%) — **sem** misturar amarelo/laranja contra o azul da Miku!
    - `preserve_warm = false` em **todos os modos ativos (`1..=6`)** para que lâmpada, feixe, LED e corona da mesma zona exibam **uma única cor unificada**.
    - **Relógio coerente por frame (`tick_club_light_clock(dt_seconds)` em `lib.rs::on_tick`):** os 7 hooks só **leem** um snapshot atômico gravado uma vez por frame na main thread (zero corrida entre threads de worker!). Suavização EMA real (~2s para `avg_energy`), histerese de `Calm`/`Groove`/`Drop` (hold de 2,5s no Drop; pico isolado de kick não pisca mais!), troca de frase musical a cada `>= 3,8s` com fade DMX-512 de `1,4s`.
    - **Sem luzes artificiais:** `luau/vicewaves_telao_scanner.luau` não desenha mais `GRAPHICS::DRAW_LIGHT_WITH_RANGE` (que criava segunda cor sobreposta aos feixes nativos).
  - **`2` Miku / Anime** · **`3` Verde + Azul Split** (esquerda Verde Neon, direita/escada/VIP LEDs/bar LEDs Azul Elétrico, palco Ciano, letreiro/lobby Verde — sem preenchimento artificial) · **`4` Balada VIP Neon** · **`5` Baile Funk** · **`6` RGB Disco** · **`0` OFF**.
  - Syncs `CLOCK::GET_CLOCK_HOURS` every 1.0 s while inside NINE1NINE.
- **`Ctrl+F8`:** teleports player (or active vehicle via `PED::GET_VEHICLE_PED_IS_USING`) to `(-667.6, 471.5, 3.2)` outside NINE1NINE.
- **`F9`:** Screen/Interior Scanner v2 **+ JSON Light Map Dumper** — emits `{"dump_map":true}`, captures every distinct light & corona in NINE1NINE for 1.5 s (up to 256 deduplicated entries), and writes **`scripts/nine1nine_lights_map.json`** grouped across the 8 architectural zones!

### Verified 7-Hook Native Lighting & Corona Pipeline (`club_lights=7/7`, `audio-plugin/src/native_meta.rs`)
> **Confirmed live in-game (`game_scarlett_master.exe` `1.0.2.1`, `COFF 0x6AF783D4`):** recolored all moving-head volumetric beams, overhead stage lights, bar/sofa LED strips, chandeliers, and fixture lens star flares simultaneously!

**Why hooking only `Lights::AddSceneLight (0x002264D0)` failed:**
1. Two multi-threaded workers bypass `AddSceneLight`:
   - `0x050B2770` -> `0x025F6020` calls **`AddSceneLightCore (0x00228860)`** directly (`0x025F606F`).
   - `0x051E6E10` calls **`AddRenderLight (0x00329A70)`** directly (`0x051E6E6C`) into `g_renderLights (0x088CE130)`, uploaded by `0x051A69B0`.
2. Volumetric fog cone outer color is stored in **`[CLightSource + 0x308]`** (`VolumeOuterColour`, `u32` little-endian `0xAABBGGRR`, read by `PackGpuLight_0x200` at `0x002E80CF` / `0x002E8274` when `flags2 & 0x40000000`) — mutating only `+0x10` left beams purple.
3. Moving-head lens star flares are rendered separately by **`Coronas::Register (0x050E9100)`** (`r8d` = `0xAABBGGRR`, verified via `vpshufb` mask `[0x00, 0x04, 0x08, 0x0C]` at `0x05FC6410`).

| Hook | RVA | Patch Len | Arg / Key Notes |
| --- | --- | --- | --- |
| `AddSceneLightCore` | `0x00228860` | 17 B | `rcx = CLightSource*`, `xmm1 = sort_dist`; scales intensity |
| `AddVolLight` (call site) | `0x02123442` -> `0x050EB040` | 5 B (`E8`) | `rcx = CLightSource*`, `rdx = key`; scales intensity |
| `LightVfx` (call site) | `0x01061C11` -> `0x02123450` | 5 B (`E8`) | `r8 = CLightSource*`; scales intensity |
| `AddRenderLight` | `0x00329A70` | 15 B | `rcx = CLightSource*`; scales intensity |
| `PackGpuLight_0x80` | `0x002E72C0` | 16 B | `rcx = CLightSource*`, `rdx = out_gpu`; **`scale_intensity = false`** (avoids double-scaling) |
| `PackGpuLight_0x200` | `0x002E7620` | 19 B | **`rdx = CLightSource*`** (2nd arg, NOT `rcx`!), `rcx = out_gpu`; **`scale_intensity = false`** |
| `Coronas::Register` | `0x050E9100` | 17 B | `rcx = pos*`, `r8d = color32 (0xAABBGGRR)`; forwards all **14 args** (`[caller_rsp+0x20..+0x68]`) |

**Verified `CLightSource` (`0x3D0` bytes) field map:**
- `+0x00`: position (`vec4` `f32`)
- `+0x10`: primary RGB color (`vec3` `f32`, `0.0..1.0`)
- `+0x44`: intensity (`f32`, moving heads ~ `37381.6` lm)
- `+0x7C`: `flags` (`u32`, moving heads `0x4001161`)
- `+0x80`: `flags2` (`u32`, `0x81024000` / `0x1004000` / `0x200000`)
- `+0x84`: `ltype` (`u32`: `1` = Point/chandelier, `2` = Spot/moving head, `4` = Capsule/LED strip)
- `+0x308`: `VolumeOuterColour` (`u32` `0xAABBGGRR` — always preserve alpha `(orig >> 24) & 0xFF`)

**Verified NINE1NINE 8-zone architectural map (shared by beams, LEDs, and coronas):**
- **Interior bounding box:** `x in -705.0..=-664.0` (excludes outside alley vehicles at `x ~ -661..-659`), `y in 470.0..=522.0`, `z in 0.5..=16.0`.
- **8 zones (`classify_nine1nine_zone` in `native_meta.rs`):**
  1. `left_beams`: `ltype == 2 && y >= 486.0 && z < 7.8 && x < -680.5` (left moving-head rail, `z = 6.0`, `int ~ 37381.6`)
  2. `right_beams`: `ltype == 2 && y >= 486.0 && z < 7.8 && x >= -680.5` (right moving-head rail, `z = 6.0`, `int ~ 37381.6`)
  3. `stage_overhead`: `y >= 486.0 && z >= 7.8` (overhead dancer stage, e.g., `(-683.6, 503.8, 9.3)`, `(-677.2, 504.3, 9.3)`)
  4. `stairs_mezzanine`: `y >= 486.0 && 4.5 <= z < 7.8 && ltype != 2` (stairway LEDs & mezzanine fixtures)
  5. `vip_leds`: `y >= 486.0 && z < 4.5 && ltype == 4` (VIP sofa & booth LED strips)
  6. `dancefloor_fill`: `y >= 486.0 && z < 4.5 && ltype != 2 && ltype != 4` (lower wall sconces & floor fill)
  7. `bar_leds`: `y < 486.0 && ltype == 4` (bar counter & bottle shelf LED strips)
  8. `bar_sign_and_lobby`: `y < 486.0 && ltype != 4` (`NINE1NINE` sign, entrance chandeliers, lobby spots)
- Coronas use `corona_ltype = 2` when `y >= 486.0 && z >= 4.8` (otherwise `1`) so every moving-head lens flare resolves to the exact same zone as its beam.
- Note: `restore_17_bytes_with(addr, expected)` restores the exact 17-byte prologue of `AddSceneLightCore` and `Coronas::Register` on `uninstall()` (never reuse `EXPECTED_QUERY_PROLOGUE`).

---

## 4. NPC Preservation (`luau/vicewaves_club_dancers.luau`)

- Permanently neutralized to a 6-line stub with **zero** `on_tick`, **zero** `F7` hotkey, and **zero** `TASK::` / `PED::` / `vi-emotes-pose.asi` calls.
- Calling `TASK::CLEAR_PED_TASKS` or re-tasking nightclub peds caused dancers to abandon the dancefloor or remain displaced on stairs/ramps.
- **Crowd density note:** empty or sparse crowds in NINE1NINE during daytime (e.g., `15:22–19:08`) are **vanilla GTA VI scheduling**, not a mod bug. Peak crowds populate naturally during night hours (`22:00–02:00`) after moving away/re-entering or reloading the save.
- `native_meta.rs` (`dance_hooks = 21/21`) and `vicewaves.luau` never move or re-task NPCs.

---

## 5. Step-by-Step Playbook: Replace NINE1NINE Club Videos (ANY `.mp4` -> GTA VI 30 FPS `.bk2`)

Use this exact checklist to swap all 4 club screens in minutes without modifying any stock `.rpf`:

1. **Check `plugins/vise-vfs.ini`:** ensure:
   ```ini
   enabled = true
   mods_dir = mods
   allow_rpf_overrides = true
   log_redirects = false
   log_first_hits = true
   ```
2. **Use ONLY the proven VFS folder:**
   `C:\Jogos_C\GTA_VI_Vodka\mods\common\movies\set_dressing\`
   (Do **NOT** duplicate into `mods/movies/` or `mods/platform/movies/`.)
3. **Prepare silent 30 FPS MJPEG `.avi` intermediates with `ffmpeg`** (`-an -r 30 -c:v mjpeg -q:v 2`) at the exact target dimensions:
   - **`DN03B_CLB_1_MAIN.bk2` (`2048x1024` exact):** keep key visuals above the bottom ~15% (DJ silhouette covers it). When blending overlays or stage haze (`blend=all_mode=screen`), **ALWAYS convert both inputs to `format=gbrp` (true RGB) first**, then convert to `format=yuvj420p` at the end (blending in YUV shifts colors toward magenta!). Use subtle dark neon haze + `eq=brightness=-0.04:contrast=1.10:saturation=1.15`.
   - **`DN03B_CLB_1_DJ.bk2` & `DN03B_CLB_1_OUTSIDE.bk2` (`2048x512` exact):** use **one single full-bleed video** (no split-screen/double videos and no black bars): composite a cosine-feathered `1366x512` sharp center (`edge = 180 px`, `x = 341`) over a `gblur=sigma=24` `2048x512` background taken from the same frame (`eq=brightness=-0.05`).
   - **`DN03B_CLB_1_SMALL.bk2` (`512x384` exact):** wall TVs have aggressive HDR bloom — lower exposure with `eq=brightness=-0.10:gamma=0.82:contrast=1.10:saturation=1.12` over a dark neon haze.
4. **Encode to native Bink 2 (`KB2n`, flags `0x1`) with RAD Video Tools** (`tools/radtools/unpacked/radvideo64.exe`, local only):
   ```powershell
   tools\radtools\unpacked\radvideo64.exe binkc <input>.avi <output>.bk2 /o /#
   ```
5. **Verify the 44-byte Bink 2 header** (`struct.unpack_from("<4sIIIIIIIII", data, 0)`):
   - `magic == b"KB2n"`
   - exact `w x h` matching the table in Section 1
   - `fps_n / fps_d == 30 / 1`
   - `flags == 0x1`
6. **Deploy & restart GTA VI once:** copy all 4 `.bk2` files into `C:\Jogos_C\GTA_VI_Vodka\mods\common\movies\set_dressing\`, restart the game so Bink2 drops cached movies, and confirm in `vise.log`:
   ```text
   [vise-vfs] redirect common:/movies/set_dressing/DN03B_CLB_1_*.bk2
   ```

*(Local reference generator script: `tools/build_miku_bk2.py`, kept local outside GitHub.)*

---

## 6. Dead-Ends Already Ruled Out (Do NOT Retry)

- **`rt_id = 35` + `GRAPHICS::_DRAW_SPRITE_WITH_UV("commonmenu", ...)`:** `_SKIP_DEFAULT_RENDER_TARGET_ON_ENTITY` only freezes the side wall TVs; RAGE9 requires `u64` texture hashes (not GTA V text names), and `MAIN` / `DJ` / `OUTSIDE` have `rt_num = 0` anyway.
- **Floating 3D addon props (`mods/stream/addon/*.zdr` + `mods/textures/*.dgtex`):** clips NPCs and the VIP sofa, renders grey when `data/ttdb` is absent, and covers the native LED matrix shader instead of reusing it.
- **Wrong VFS folders (`mods/movies/set_dressing/` and `mods/platform/movies/set_dressing/`):** ignored by the game; only `mods/common/movies/set_dressing/` redirects.
- **Blending/screening in YUV instead of `format=gbrp`:** introduces a magenta color cast on overlays and stage haze.
- **Non-exact dimensions (e.g. `2046x512`) or embedded audio tracks:** always output exact `2048x1024`, `2048x512`, `512x384` with `-an`.
- **Hooking only `Lights::AddSceneLight (0x002264D0)`:** misses the `AddSceneLightCore (0x00228860)` and `AddRenderLight (0x00329A70)` worker paths, leaves `[CLightSource + 0x308]` volumetric outer color untouched, and leaves `Coronas::Register (0x050E9100)` lens star flares unchanged. Use the full 7-hook pipeline (`club_lights=7/7`).
- **`Shift+F8` Photo-Mode managed lights (`_ACTIVATE_SCRIPT_LIGHTS` / `_ADD_MANAGED_LIGHT`):** freezes/hangs `vodka.exe` immediately during live gameplay. Do NOT re-add.
- **`ITEMSETS` + `GRAPHICS::_SET_LIGHTS_COLOR_FOR_ENTITY` on 256 club objects:** finds `objs=256 lit=185` but does NOT recolor the volumetric moving-head beams; adds unnecessary 15 Hz overhead.

