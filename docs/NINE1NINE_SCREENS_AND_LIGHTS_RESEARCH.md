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

> **Repo hygiene:** Rendered custom `.bk2` videos (~66 MB) and third-party/test tools (`tools/openrage/`, `tools/radtools/`, `tools/red_test/`, `tools/miku_bk2/`, `tools/donor/`, `tools/vise_prop_tools/`) MUST stay local and out of GitHub (copyright / repo size).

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
- **`F8` (cycles 1 -> 2 -> 3 -> 4 -> 0 OFF):** 9-zone RGB beat-synced lighting inside NINE1NINE (`interior_id == 217089`), **AUTO-ON Mode 1** (`Miku / Anime`), using `GRAPHICS::DRAW_LIGHT_WITH_RANGE`.
  - Palettes: `1` Miku/Anime (Turquoise/Pink/Cyan/Violet), `2` Balada VIP Neon, `3` Baile Funk, `4` RGB Disco, `0` OFF.
  - Listens to `vicewaves:beat` and falls back to a smooth 126 BPM pulse when no recent audio beat event arrives (> 1.5 s).
  - Covers: DJ upper stage, DJ booth front, left/right sweeping dancefloor, right/left VIP sofas, mezzanine stairs, left/right ceiling trusses.
- **`Shift+F8` (experimental):** toggles 2 native managed ceiling spotlights (`GRAPHICS::_ACTIVATE_SCRIPT_LIGHTS`, `_ADD_MANAGED_LIGHT`, `_SET_LIGHT_TYPE(1)`, `_SET_LIGHT_POSITION`, `_SET_LIGHT_DIRECTION`, `_SET_LIGHT_COLOUR`, `_SET_LIGHT_INTENSITY`, `_SET_LIGHT_VISIBLE`). Cleanly removed on toggle OFF or `on_unload`.
  - Scanner confirmed the club has **`managed_presets = 6`** native managed light presets in the engine.
- **`Ctrl+F8`:** teleports player (or active vehicle via `PED::GET_VEHICLE_PED_IS_USING`) to `(-667.6, 471.5, 3.2)` outside NINE1NINE.
- **`F9`:** Screen/Interior Scanner v2 (raycasts geometry & objects, logs `int_hash`, `room_key`, `managed_lights`, `managed_presets`, and entity RT metadata).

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

