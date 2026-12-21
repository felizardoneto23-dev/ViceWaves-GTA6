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
