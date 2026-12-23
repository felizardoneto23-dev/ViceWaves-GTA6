# GTA VI (`1.0.2.1`) RAGE Audio Research & ViceWaves Architecture

> **Source binary:** `game_scarlett_master.exe` (`COFF 0x6AF783D4`, build `1.0.2.1`)
> **Native map:** `profiles/natives.1.0.2.1.json`
> **Purpose:** Permanent reference of binary-verified RAGE radio/emitter structures, voice DSP offsets, and verified natives used by ViceWaves (`audio-plugin/` + `luau/vicewaves.luau`).

---

## 1. Radio Emitter Vtables & Update Path

`audRadioEmitter::Update` lives at RVA **`0x052682C0`**:
- Reads active station pointer at `[emitter + 0x1C0]`.
- Computes primary/secondary linear audibility and stores them at `[emitter + 0x3CC]` (`f32`) and `[emitter + 0x3D0]` (`f32`).
- Dispatches primary voice update (`0x0042B9D0` + `vtable[0xA8]`) and secondary voice update (`0x0042B830` + `vtable[0xB0]`).

### Verified Emitter Vtables

| Kind | `vt_kind` | Vtable RVA | Struct Size | `+0xA8` Impl | `+0xB0` Impl | Position & Indoor Flag |
| --- | --- | --- | --- | --- | --- | --- |
| `STATIC_A` | `1` | `0x061D9940` | `0x440` (`0x0245CAF4`) | `0x0245CB80` | `0x01F739D0` | `[+0x3F0]` vec3, `[+0x408]` ptr != 0 |
| `STATIC_B` | `1` | `0x061D9B80` | `0x440` (`0x0245CAF4`) | `0x0245CB80` | `0x01F739D0` | `[+0x3F0]` vec3, `[+0x408]` ptr != 0 |
| `STATIC_C` | `2` | `0x061D96F0` | — | `0x0526A090` | `0x01F739D0` | `[+0x3F0]` vec3, outdoor (`false`) |
| `DYNAMIC_PROP` | `3` | `0x061D9DC0` | — | `0x01F74E40` | `0x01F739D0` | `ptr=[+0x3F0]` -> `[ptr]` vec3, `[ptr+0x48]` != 0 |

### `STATIC_A/B` Emitter Pre-Filter Fields (verified in `0x0245CB80`)
Do **NOT** read `+0x42C..+0x434` on `STATIC_C` or `DYNAMIC_PROP`! Only valid on `STATIC_A/B` (`0x440` size):
- **`[emitter + 0x42C]` (`f32`)**: environmental wetness/reverb -> `0x051730B0`
- **`[emitter + 0x430]` (`u32`)**: LPF cutoff Hz -> `0x05020B00`
- **`[emitter + 0x434]` (`u32`)**: HPF cutoff Hz -> `0x05021A20`

### Outdoor Nightclub Speaker Boost (`native_meta.rs`)
- `SetVoiceVolumeDb` = `0x04E63040` (range `[-300, +24]` dB).
- All 7 emitter call/jmp sites inside `0x052682C0`:
  - `0x0042BB09`, `0x05172E93`, `0x0526A1BC`, `0x0245CC6B`, `0x0042B95E`, `0x01F73A82` (jmp, final boost), `0x01F74F57` (call, final boost in `DYNAMIC_PROP +0xA8`).
- `NINE1NINE` (`0x131E8287`) and `Jack of Hearts` (`0x231EE310`) on `VT_RVA_DYNAMIC_PROP` receive `+9.0 dB` (clamped `<= +12.0 dB`), leaving silent (`<= -90 dB`) and muted (`-144 dB`) voices untouched.

---

## 2. Shared Occlusion / Filter / EQ Applicator (`0x051729D0`) & Live `voice` Struct

`0x051729D0` writes the **final combined RAGE acoustic parameters** (walls + doors + ceiling + room + distance) into the live `voice` ring buffer — covering **ALL emitter classes** (`STATIC_A/B`, `STATIC_C`, and `DYNAMIC_PROP`, including Jason's house stereo, bars, lounges, shops, and street boomboxes!).

### Ring Buffer Addressing (CRITICAL SAFETY INVARIANT)
- Current frame index global: **`u32` at RVA `0x0764E82C`**
- Slot stride: **`0xA0`** bytes (`slot = voice_ptr + (frame_idx as usize) * 0xA0`)
- **SAFETY RULE:** Always verify `voice_ptr != 0` AND `frame_idx < 4` before dereferencing `slot`!

### Verified `voice` Slot Offsets

| Offset (from `slot`) | Type | Setter RVA | Meaning / Verified Bounds |
| --- | --- | --- | --- |
| `+0x35C` | `f32` | `0x051732C0` | Parametric EQ Band 0 gain (dB), verified `[-100.0, 24.0]` |
| `+0x360` | `f32` | `0x05173320` | Parametric EQ Band 0 Q, verified `[0.1, 18.0]` |
| `+0x364` | `u16` | `0x05173280` | Parametric EQ Band 0 frequency (Hz), clamped `<= 0x5DC0` (`24000`) |
| `+0x36C` | `f32` | `0x051732C0` | Parametric EQ Band 1 gain (dB), verified `[-100.0, 24.0]` |
| `+0x370` | `f32` | `0x05173320` | Parametric EQ Band 1 Q, verified `[0.1, 18.0]` |
| `+0x374` | `u16` | `0x05173280` | Parametric EQ Band 1 frequency (Hz), clamped `<= 0x5DC0` (`24000`) |
| `+0x3B4` | `f16` | `0x051730B0` | Environmental wetness / reverb factor (`vcvtps2ph`) |
| `+0x3C4` | `u16` | `0x05020B00` | Final LPF cutoff (Hz), verified `[100, 20000]` |
| `+0x3C6` | `u16` | `0x05173100` | LPF Q / resonance (`[0.07, 10.0] * 100.0`) |
| `+0x3C8` | `u16` | `0x05021A20` | Final HPF cutoff (Hz), verified `[0, 0x5D5C]` (`23900`) |
| `+0x3CA` | `u16` | `0x05173180` | HPF Q / resonance (`[0.07, 10.0] * 100.0`) |
| `+0x3CE` | `u8` | `0x051730D0` | Occlusion / wet percentage (`0..=100`, scale `100.0`) |

### Capture Hook Point
- ViceWaves already hooks **`0x05172E93`** (inside `0x051729D0`) via `hook_per_emitter_voice_vol(voice, vol_db)`.
- In `0x052682C0`, **primary voice** `0x0042B9D0` (`[emitter+0x338]` -> calls `0x051729D0` occlusion/LPF/HPF/EQ + `vtable[+0xA8]`) runs **FIRST**, and **secondary voice** `0x0042B830` (`[emitter+0x340]` -> no `0x051729D0`) runs **SECOND**.
- **CRITICAL INVARIANT:** `CAPTURED_EMITTER_VOICE` MUST only capture when currently `0` (`if f.get() == 0 { f.set(voice as usize); }`) so the secondary voice never overwrites the primary voice!
- Immediately after `orig(emitter)` returns, `hook_emitter_update_audio` reads the sanitized primary `voice` slot (`LPF`, `HPF`, `f16 env`, `occ_pct`, `EQ0`, `EQ1`) into `ObservedWorldEmitter`.

### Directional Cone Note
- `DYNAMIC_PROP +0xA8` (`0x01F74FE3`) and `STATIC_C +0xA8` (`0x0526A5A2`) both call `0x526A670` to apply emitter orientation/directivity vectors.

---

## 3. Verified `1.0.2.1` Natives Used for Acoustics & Weather

| Native Name | Signature | Hash / RVA | Purpose |
| --- | --- | --- | --- |
| `INTERIOR::IS_COLLISION_MARKED_OUTSIDE` | `v3->b` | `0xAE81DA4D0D6EC694` / `0x03E934B0` | Instant tunnel / underground garage / deep overpass detector (`interior == 0 && outside == false`) |
| `INTERIOR::GET_INTERIOR_FROM_PRIMARY_VIEW` | `->i32` | `0x0EDA39AA4375D7E0` / `0x03E85E60` | Camera interior ID for smooth doorway transitions |
| `INTERIOR::GET_INTERIOR_LOCATION_AND_NAMEHASH` | — | `0xC3D4FD797BAE1782` / `0x03E85EB0` | Exact interior name hash lookup |
| `AUDIO::IS_RADIO_RETUNING` | `->b` | `0xB5DEB19A5EAE58C6` / `0x04BF66A0` | Detects live dial retuning for FM sweep static |
| `VEHICLE::GET_VEHICLE_CLASS` | `h->i32` | `0xB9A1D69F41F0839E` / `0x04A862E0` | Open vehicles (`8` bike, `13` bicycle, `14` boat) |
| `VEHICLE::IS_VEHICLE_A_CONVERTIBLE` | `h,b->b` | `0x4393C2F18484220C` / `0x04A89C00` | Convertible detection |
| `VEHICLE::GET_CONVERTIBLE_ROOF_STATE` | `h->i32` | `0xB0FD0B996326BA85` / `0x04A82590` | Roof states `1, 2, 3` = open |
| `VEHICLE::GET_VEHICLE_DOOR_ANGLE_RATIO` | `h,i32->f32` | `0x098A5D55219FEBD4` / `0x04A86410` | Doors/trunk openness (`0..5`) |
| `VEHICLE::IS_VEHICLE_DOOR_DAMAGED` | `h,i32->b` | `0x1CCF9BB8A9653CFA` / `0x04A89F80` | Missing/broken door |
| `VEHICLE::ARE_ALL_VEHICLE_WINDOWS_INTACT` | `h->b` | `0x5BC35F59B5296BF2` / `0x04A7EAD0` | Broken glass leakage |
| `MISC::SET_WEATHER_TYPE` | `u32,b,b,b,f32,b,b` | `0x03E920D0` -> `0x02370EB0` | Single-call flicker-free native weather transition (`dur * 1000.0 ms`, `persist = true`) |

---

## 4. ViceWaves 6 Acoustic Modes (`player.rs`)

| Mode | Name | Characteristics | DJ Vinhetas |
| --- | --- | --- | --- |
| `0` | `CarCabin` | Exact `40 Hz` HPF (`hpf_alpha`, NOT clamped `one_pole_alpha`), `16.2 kHz` LPF, tight cabin reflection when closed; exterior/neighbor dynamically scale by vehicle openness | Allowed |
| `1` | `ClubPA` | **100% PROTECTED / UNCHANGED** — mono-coherent `102 Hz` sub, `4.5 kHz` air, `ClubReverb` (`RT60 ~0.8s`), auto-DJ 8s bass-swap | Blocked |
| `2` | `SmallSpeaker` | 2-pole `~260 Hz` HPF, `5.8 kHz` LPF, `900 Hz` table-speaker body, near-mono `25/75`, short `RoomReverb` indoors + live RAGE voice mirror | Blocked |
| `3` | `VenueAmbient` | Bars/lounges/shops/restaurants: `105 Hz–9.2 kHz` (or live RAGE `LPF/HPF` + 2-band peaking EQ), `1.2 kHz` warmth, `54/46` stereo, `RoomReverb` (`RT60 ~0.35s`) scaled by `+0x42C`/`+0x3B4` | Blocked |
| `4` | `OutdoorPA` | Outdoor static PAs: `135 Hz–11.8 kHz` (or live RAGE `LPF/HPF` + 2-band peaking EQ), `1.4 kHz` projection, `42/58` dispersion | Blocked |
| `5` | `Headphones` | Clean transparent personal stereo (**`24 Hz–19.5 kHz`**), zero speaker/cabin coloration, zero reverb | Allowed |

---

## 5. Key Safety & Maintenance Invariants

1. **Always preserve `ClubPA` Mode `1`** — bypass live RAGE voice EQ and FM tunnel static whenever `target_mode == 1`.
2. **Always guard `voice` reads** — verify `voice_ptr != 0` and `frame_idx < 4` before reading `voice + frame_idx * 0xA0`.
3. **Never clamp sub-77 Hz HPFs through `one_pole_alpha`** — `one_pole_alpha` clamps its floor at `0.01` (`~76.8 Hz` @ `48 kHz`). Always use `hpf_alpha` for modes `0, 3, 4, 5`.
4. **Podcasts are immune to FM static** — force `fm_static = 0.0` when `StationMode::Podcast`.
5. **Luau file-level local cap** — `luau/vicewaves.luau` sits at `237` unindented `^local ` declarations; never add new file-level `local` declarations (store state on `state` or inside `do ... end` blocks).
6. **Live World Radio wire budget** — `bridge.rs` uses `CHUNK_COUNT = 6` (`23.4 KB`). Keep `WE=` trailing fields compact.

---

## Carro, NPCs e queda com a distancia (analise de 23/12/2026)

O jogo tem **8** tabelas de fonte de radio (todas passam por `0x052682C0`): as 4 ja conhecidas e
`0x061D8DD0` (base), `0x061D9010` (ligada a uma pessoa), `0x061D9250` (base "presa a uma entidade") e
**`0x061D94A0` = carro**. Codigo do mod: `audio-plugin/src/carros.rs`.

| Campo da fonte | O que e |
|---|---|
| `+0x3E8` | veiculo; posicao em `+0x70` (x, y, z) **mais o quadrado do mapa** em `+0x7C`/`+0x7E` (i16, 32 m cada): `0x04DC3790` |
| `+0x3D7` | radio ligado |
| `+0x1C0` | estacao |
| `+0x39C` | aberto, 0 a 1 (vem do componente `0x172FEB5A`, `+0x94`: portas, vidros, capota) |
| `+0x1C8` | bloco de ajustes, pares fechado/aberto a partir de `+0x30` |
| `+0x3CC` / `+0x3D0` | peso da voz de fora / de dentro (cruza ao entrar e sair) |

Bloco (`0x051729D0`): `30` volume dB, `38` envio, `40` LPF, `48` Q, `50/58/60` faixa 1 (Hz/dB/Q),
`68/70/78` faixa 2, `80` HPF, `88` Q, `90` oclusao, `98` dB pelo giro do motor (curva `A0`). Frequencias
misturam por oitavas: `n = log2(f/20000)/11,5134 + 1`.

**NPCs** (`0x00224C20`, componente `Radio` `0x6E24E5B7`): o jogo sorteia por carro se o radio esta
ligado, a estacao e o quanto esta aberto. O mod le o resultado em vez de sortear.

**Distancia** (`0x04DAFB70` + `0x04DB0410`): escala `s` do som (objeto de som `+0x6C`):
`s < 1: m = d/s`; `d <= 5: m = d`; senao `m = 5 + (d-5)/s`. Volume 0 dB ate `m = 5`; depois
`-20*log10(m) - 8 + 24,954*(1-(m-5)/50)`, o reforco acaba em 55 m. Teto 0, piso -100 dB.
Em ambiente fechado o jogo soma `10*log10(Q/(4*pi*m^2) + 4/R)`; `R` vem da sala e nao e usado no mod.

**Dentro do carro e no fone** (`0x0042B830`) o jogo so mexe no volume: nenhum filtro.

Prova: `ferramentas/prova_jogo/` roda as funcoes do proprio executavel (do dono do jogo, nunca no
repositorio) e compara: 1.686 distancias (pior caso 0,03 dB) e 400 misturas (so arredondamento).

Ainda nao medido: a diferenca entre a radio de dentro e a da rua na mesa de som do jogo
(`Guard.car_gain` usa 0,7).
