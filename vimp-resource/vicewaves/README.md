# ViceWaves — VI:MP Server Integration Resource

FiveM-compatible VI:MP resource (`fxmanifest.lua` + server/client Lua) that synchronizes **ViceWaves** stations, **3D nightclubs** (including **NINE1NINE**), **car radios**, and **portable speakers** across all connected players.

## How Sync Works
1. **Server (`server/main.lua`)** maintains a single authoritative master clock per station (`stationClocks`), plus synced tables for clubs, vehicles (`vehNetId`), and portable speakers.
2. Every player evaluates their own 3D position and spatial DSP locally (`client/main.lua`), then sends `play_track` / `select` / `set_duck` commands to `vicewaves_audio.asi` so everyone hears the exact same song and timestamp without any server audio streaming load.

## Setup
1. Copy `vimp-resource/vicewaves/` into your VI:MP server's `resources/` folder.
2. Add `ensure vicewaves` to `server.cfg`.
3. Match `Config.Stations` in `shared/config.lua` with the track filenames and durations distributed in players' `vicewaves_stations/` folders.

## Commands & Exports
- **Admin / DJ Commands:**
  - `/clubstation <clubId> <stationId>` — change a club's live station for all players
  - `/clubplay <clubId> <stationId> <trackQuery>` — trigger a synced track from `0:00` in the club
  - `/clubskip <clubId>` — skip to the next track for everyone
- **Player Commands:**
  - `/vwradio <stationId>` — sync your current vehicle's station (omit `stationId` to clear)
  - `/caixinha [stationId]` / `/tirarcaixinha` — place or remove a synced 28m 3D speaker
- **Client Bridge:** `client/main.lua` dispatches ViceWaves JSON payloads via `ViceWavesNativeSend` (if registered by `vimp.asi` / `vicewaves_audio.asi`) or `TriggerEvent('vicewaves:bridge:cmd', cmd)`.
