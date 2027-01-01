//! Byte-verified, clean-room GTA VI `1.0.2.1` native radio metadata & world-receiver bridge.
//!
//! Hooks two read-only query functions inside `game_scarlett_master.exe` (`COFF 0x6AF783D4`):
//!   - `0x04C0BBD0` (`AUDIO::_FIND_ENTITY_RADIO_SONG_TEXT` impl)
//!   - `0x04C0BD00` (`AUDIO::_FIND_ENTITY_RADIO_ARTIST_TEXT` impl)
//!
//! When the game's native radio wheel or world speaker UI queries the song/artist label of an
//! entity (vehicle, safehouse stereo `CObject`, or portable speaker) tuned to a ViceWaves slot:
//!   1. Records the entity's 16-byte `scrGuid` + tuned `station_hash` so Luau automatically
//!      discovers safehouse stereos and portable speakers in 3D without guessing prop hashes.
//!   2. Returns our two dedicated JOAAT32 label hashes (`VW_SONG_LABEL_HASH`, `VW_ARTIST_LABEL_HASH`)
//!      whose UTF-8 strings Luau updates live via `VISE::_SET_TEXT_LABEL`, showing real Song Title
//!      and Artist directly underneath the station name on GTA VI's native radio wheel!
//!
//! Safety: Every single prologue byte (17 bytes each) plus `0x04C08790` (`GetEntityRadioStation`)
//! is verified before writing a single instruction. On any mismatch or non-1.0.2.1 build, the
//! hooks remain cleanly disabled and all original bytes are restored on plugin shutdown.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, TryLockError};
use std::time::{Duration, Instant};

pub const VW_SONG_LABEL_HASH: u32 = 0x5657_5331; // "VWS1" fallback
pub const VW_ARTIST_LABEL_HASH: u32 = 0x5657_4131; // "VWA1" fallback

const EXPECTED_COFF_TIMESTAMP: u32 = 0x6AF7_83D4;
const VT_RVA_STATIC_A: usize = 0x061D_9940;
const VT_RVA_STATIC_B: usize = 0x061D_9B80;
const VT_RVA_STATIC_C: usize = 0x061D_96F0;
const VT_RVA_DYNAMIC_PROP: usize = 0x061D_9DC0;
/// Nightclub `DYNAMIC_PROP` speaker station hashes (`NINE1NINE`, `Jack of Hearts`).
const CLUB_OUTDOOR_SPEAKER_HASHES: [u32; 2] = [0x131E_8287, 0x231E_E310];
/// Boost applied to GTA VI's native outdoor club speakers before RAGE's 3D rolloff/DSP.
const CLUB_OUTDOOR_SPEAKER_BOOST_DB: f32 = 9.0;
/// Safe ceiling below `SetVoiceVolumeDb` (`0x04E63040`) hard max of `+24.0 dB` (`0x615AEC0`).
const CLUB_OUTDOOR_SPEAKER_MAX_DB: f32 = 12.0;
/// Leave silent (`-100 dB`) voices untouched.
const CLUB_OUTDOOR_SPEAKER_MIN_ACTIVE_DB: f32 = -90.0;

fn club_outdoor_speaker_boost_db(vt_rva: usize, station_hash: u32) -> f32 {
    if vt_rva == VT_RVA_DYNAMIC_PROP && CLUB_OUTDOOR_SPEAKER_HASHES.contains(&station_hash) {
        CLUB_OUTDOOR_SPEAKER_BOOST_DB
    } else {
        0.0
    }
}

fn apply_emitter_voice_db(vol_db: f32, muted: bool, boost_db: f32) -> f32 {
    if muted {
        -144.0
    } else if boost_db > 0.0 && vol_db.is_finite() && vol_db > CLUB_OUTDOOR_SPEAKER_MIN_ACTIVE_DB {
        (vol_db + boost_db).min(CLUB_OUTDOOR_SPEAKER_MAX_DB)
    } else if boost_db < 0.0 && vol_db.is_finite() {
        vol_db + boost_db
    } else {
        vol_db
    }
}
const WORLD_EMITTER_REPLACE_MARGIN: f32 = 0.02;
const WORLD_EMITTER_REPLACE_DELAY: Duration = Duration::from_millis(180);
const WORLD_EMITTER_EXPIRE: Duration = Duration::from_millis(380);
const WORLD_EMITTER_OURS_MIN_VOL: f32 = 0.002;
const WORLD_EMITTER_ANY_MIN_VOL: f32 = 0.005;
const RVA_G_RADIO_AUDIO_ENTITY: usize = 0x0AB5_CDF8;
const RVA_GET_ENTITY_RADIO_STATION: usize = 0x04C0_8790;
const RVA_GET_ENTITY_RADIO_GENRE: usize = 0x04C0_88C0;
const RVA_FIND_SONG_TEXT: usize = 0x04C0_BBD0;
const RVA_FIND_ARTIST_TEXT: usize = 0x04C0_BD00;
const RVA_GET_RADIO_VOLUME_DB: usize = 0x0245_8A30;
const RVA_SET_VOICE_VOLUME_DB: usize = 0x04E6_3040;
const RVA_GET_STATION_GENRE_INFO: usize = 0x0245_C030;
const RVA_IS_STATION_PLAYING_MUSIC: usize = 0x0245_C590;
const RVA_EMITTER_EFFECTIVE_VOL: usize = 0x0245_C0A0;
const RVA_EMITTER_UPDATE_AUDIO: usize = 0x0526_82C0;
const RVA_FIND_LOUDEST_STATION: usize = 0x0246_2950;
const RVA_GET_STATION_BY_HASH: usize = 0x009C_9040;
const RVA_IS_MUSIC_CORE_IMPL: usize = 0x00C0_4890;
const RVA_IS_MUSIC_CORE_JMP: usize = 0x00C0_4880;
const RVA_GET_CURRENT_MUSIC_TRACK: usize = 0x0510_3030;
const RVA_GET_TRACK_JMP: usize = 0x0510_3000;
const RVA_GET_ENTITY_STATION_PTR: usize = 0x009C_9000;
const RVA_IS_STATION_DANCEABLE_IMPL: usize = 0x00C0_4800;
const RVA_IS_TRACK_DANCE_WIN: usize = 0x008D_C300;
const RVA_IS_DANCEABLE_CALL: usize = 0x00C0_47A1;
const RVA_COND_ENT_STATION_CALL: usize = 0x0371_7C18;
const RVA_COND_DANCEABLE_TRACK: usize = 0x0433_1A10;
const RVA_COND_TRACK_TIME: usize = 0x0430_CD70;
const RVA_DANCE_FIND_STATION_CALL: usize = 0x02FD_9879;
const RVA_GET_CLOSEST_STATION: usize = 0x0510_3010;
const RVA_QUERY_CLOSEST_ST_CALL: usize = 0x0433_1568;
const RVA_PED_DANCE_REASON: usize = 0x008D_C170;
const RVA_COND_BEAT_TRACK: usize = 0x043E_2CE0;
const RVA_ADD_SCENE_LIGHT_CORE: usize = 0x0022_8860;
const RVA_ADD_RENDER_LIGHT: usize = 0x0032_9A70;
const RVA_PACK_GPU_LIGHT_80: usize = 0x002E_72C0;
const RVA_PACK_GPU_LIGHT_200: usize = 0x002E_7620;
const RVA_CORONAS_REGISTER: usize = 0x050E_9100;
const RVA_ADD_VOL_LIGHT_IMPL: usize = 0x050E_B040;
const RVA_ADD_VOL_LIGHT_CALL: usize = 0x0212_3442;
const RVA_LIGHT_VFX_IMPL: usize = 0x0212_3450;
const RVA_LIGHT_VFX_CALL: usize = 0x0106_1C11;
const RVA_G_MISSION_FLAG: usize = 0x09E4_0E38;
const RVA_BINK_OPEN_WRAPPER: usize = 0x0442_EFE0;
const RVA_BW_MOVIE_UPDATE: usize = 0x0442_F340;
const RVA_BW_MOVIE_DECODE: usize = 0x002E_F0E0;
const RVA_WX_TYPES: usize = 0x0AB4_5E80;
const WX_TYPE_STRIDE: usize = 0x38;
const WX_CLOUD_STRIDE: usize = 0x170;
const WX_CLOUD_MAP_A_OFF: usize = 0x154;
const WX_CLOUD_MAP_B_OFF: usize = 0x158;
const HASH_AM_HURRICANE: u32 = 0x0365_3F47;
const HASH_AM_RAIN: u32 = 0x2F55_E2BE;
const HASH_HURRICANE_CLOUD_A: u32 = 0x3A07_EB48;
const HASH_HURRICANE_CLOUD_B: u32 = 0xC7B2_069E;
const RVA_HEAT_HAZE_CALL: usize = 0x017B_DFB2;
const EXPECTED_HEAT_HAZE_CALL: [u8; 5] = [0xE8, 0xB9, 0xFF, 0x12, 0x01];
const RVA_HEAT_HAZE_RENDER_FN: usize = 0x028E_DF70;
const RVA_HEAT_HAZE_SKIP_RT_PTR: usize = 0x0A95_8670;
const RVA_UI_PIC_RESOLVE: usize = 0x0403_7A10;
const RVA_UI_PIC_GATE1: usize = 0x013B_8A20;
const RVA_UI_PIC_GATE2: usize = 0x015B_E960;
const PROLOGUE_OFF_UI_PIC_RESOLVE: usize = 0x12;
const PROLOGUE_OFF_UI_PIC_GATE1: usize = 0x19;
const PROLOGUE_OFF_UI_PIC_GATE2: usize = 0x11;
const MAX_WHEEL_PIC_OVERRIDES: usize = 64;
const EXPECTED_BINK_OPEN_WRAPPER_PROLOGUE: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28,
];
const EXPECTED_BW_MOVIE_UPDATE_PROLOGUE: [u8; 14] = [
    0x56, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x8A, 0x81, 0xC4, 0x01, 0x00, 0x00, 0x3C, 0x09,
];
const EXPECTED_BW_MOVIE_DECODE_PROLOGUE: [u8; 19] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x8A, 0x81, 0xC4,
    0x01, 0x00, 0x00,
];
const EXPECTED_ADD_SCENE_LIGHT_CORE_PROLOGUE: [u8; 17] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0xC5, 0xF8, 0x29, 0x74, 0x24,
    0x20,
];
const EXPECTED_ADD_RENDER_LIGHT_PROLOGUE: [u8; 15] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40,
];
const EXPECTED_PACK_GPU_LIGHT_80_PROLOGUE: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x58,
];
const EXPECTED_PACK_GPU_LIGHT_200_PROLOGUE: [u8; 19] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x18,
    0x03, 0x00, 0x00,
];
const EXPECTED_CORONAS_REGISTER_PROLOGUE: [u8; 17] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x50, 0xC5, 0x78, 0x29, 0x54, 0x24,
    0x40,
];
const EXPECTED_ADD_VOL_LIGHT_CALL: [u8; 5] = [0xE8, 0xF9, 0x7B, 0xFC, 0x02];
const EXPECTED_LIGHT_VFX_CALL: [u8; 5] = [0xE8, 0x3A, 0x18, 0x0C, 0x01];

/// Active NINE1NINE native scene-light override mode:
/// `0=OFF, 1=AUTO (Hora + Momento + Estacao), 2=Miku, 3=Verde+Azul Split, 4=VIP, 5=Funk, 6=RGB`.
static CLUB_LIGHT_MODE: AtomicU32 = AtomicU32::new(1);
static CLUB_GAME_HOUR: AtomicI32 = AtomicI32::new(-1);
static CLUB_STATION_VIBE: AtomicU32 = AtomicU32::new(0);
static CLUB_VIDEO_CUE: AtomicU32 = AtomicU32::new(0);
const CLUB_SCREEN_COUNT: usize = 4;
const CLUB_THEME_COUNT: usize = 7;
const CLUB_SCREEN_NAMES: [&str; CLUB_SCREEN_COUNT] = ["MAIN", "DJ", "SMALL", "OUTSIDE"];
static CLUB_MOVIE_PTRS: [AtomicU64; CLUB_SCREEN_COUNT] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];
static CLUB_MOVIE_BINKS: [AtomicU64; CLUB_SCREEN_COUNT] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];
static CLUB_MOVIE_TOTAL_FRAMES: [AtomicU32; CLUB_SCREEN_COUNT] = [
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
];
static CLUB_MOVIE_RECOVERY_LOGS: [AtomicU32; CLUB_SCREEN_COUNT] = [
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
];
static CLUB_MOVIE_LAST_THEME: [AtomicU32; CLUB_SCREEN_COUNT] = [
    AtomicU32::new(u32::MAX),
    AtomicU32::new(u32::MAX),
    AtomicU32::new(u32::MAX),
    AtomicU32::new(u32::MAX),
];
static CLUB_VIDEO_CHAPTERS: [[AtomicU64; CLUB_THEME_COUNT]; CLUB_SCREEN_COUNT] = [
    [
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
    ],
    [
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
    ],
    [
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
    ],
    [
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
    ],
];
static CLUB_VIDEO_LOG_QUEUE: Mutex<Vec<String>> = Mutex::new(Vec::new());
static STORM_SKY_WANTED: AtomicBool = AtomicBool::new(true);
static STORM_SKY_FORCE_SYNC: AtomicBool = AtomicBool::new(true);
static NO_HEAT_HAZE_ENABLED: AtomicBool = AtomicBool::new(true);
static HEAT_HAZE_CALL_ADDR: AtomicU64 = AtomicU64::new(0);

struct StormSkyBackup {
    type_ptr: usize,
    orig_cloud: usize,
    orig_rain: u32,
    patched_rain: bool,
    _copy_cloud: Box<[u8; WX_CLOUD_STRIDE]>,
}

#[derive(Default)]
struct StormSkyState {
    applied: bool,
    verified_failed: bool,
    slots: Vec<StormSkyBackup>,
}

static STORM_SKY_STATE: Mutex<StormSkyState> = Mutex::new(StormSkyState {
    applied: false,
    verified_failed: false,
    slots: Vec::new(),
});

const fn joaat_lower_bytes(s: &[u8]) -> u32 {
    let mut h: u32 = 0;
    let mut i = 0;
    while i < s.len() {
        let b = s[i];
        let lc = if b >= b'A' && b <= b'Z' { b + 32 } else { b };
        h = h.wrapping_add(lc as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h = h.wrapping_add(h << 15);
    h
}

const HASH_AM_HEAVYRAIN: u32 = joaat_lower_bytes(b"am_heavyrain");
const HASH_AM_THUNDER_STORM: u32 = joaat_lower_bytes(b"am_thunder_storm");
const HASH_AM_TROPICAL_STORM: u32 = joaat_lower_bytes(b"am_tropical_storm");

fn patch_cloud_record_for_storm_sky(orig: &[u8; WX_CLOUD_STRIDE]) -> Box<[u8; WX_CLOUD_STRIDE]> {
    let mut copy = Box::new(*orig);
    copy[WX_CLOUD_MAP_A_OFF..WX_CLOUD_MAP_A_OFF + 4]
        .copy_from_slice(&HASH_HURRICANE_CLOUD_A.to_le_bytes());
    copy[WX_CLOUD_MAP_B_OFF..WX_CLOUD_MAP_B_OFF + 4]
        .copy_from_slice(&HASH_HURRICANE_CLOUD_B.to_le_bytes());
    copy
}

pub fn set_weather_fx(storm_sky: Option<bool>, no_heat_haze: Option<bool>) {
    if let Some(v) = storm_sky {
        STORM_SKY_WANTED.store(v, Ordering::Release);
        STORM_SKY_FORCE_SYNC.store(true, Ordering::Release);
    }
    if let Some(v) = no_heat_haze {
        NO_HEAT_HAZE_ENABLED.store(v, Ordering::Release);
    }
}

pub fn take_storm_sky_force_sync() -> bool {
    STORM_SKY_FORCE_SYNC.swap(false, Ordering::AcqRel)
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn restore_storm_sky_locked(st: &mut StormSkyState) -> usize {
    let n = st.slots.len();
    for slot in st.slots.drain(..) {
        if slot.type_ptr != 0 {
            unsafe {
                *((slot.type_ptr + 0x28) as *mut usize) = slot.orig_cloud;
                if slot.patched_rain {
                    *((slot.type_ptr + 0x20) as *mut u32) = slot.orig_rain;
                }
            }
        }
    }
    st.applied = false;
    n
}

pub fn sync_storm_sky_if_needed() -> Option<String> {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        if !INSTALLED.load(Ordering::Acquire) {
            return None;
        }
        let wanted = STORM_SKY_WANTED.load(Ordering::Acquire);
        let mut st = match STORM_SKY_STATE.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        if !wanted {
            if !st.applied {
                return None;
            }
            let n = restore_storm_sky_locked(&mut st);
            return Some(format!(
                "ViceWaves weather_fx: storm_sky=OFF ({n} climas restaurados ao original)"
            ));
        }
        if st.applied || st.verified_failed {
            return None;
        }
        let base = IMAGE_BASE.load(Ordering::Acquire) as usize;
        if base == 0 {
            return None;
        }
        unsafe {
            let wx = base + RVA_WX_TYPES;
            let num_types = *(wx as *const u32) as usize;
            let num_clouds = *((wx + 0x04) as *const u32) as usize;
            let clouds_base = *((wx + 0x18) as *const usize);
            let types_base = *((wx + 0x38) as *const usize);
            if num_types == 0
                || num_types > 512
                || num_clouds == 0
                || num_clouds > 128
                || clouds_base == 0
                || types_base == 0
            {
                return None;
            }
            let clouds_end = clouds_base.saturating_add(num_clouds.saturating_mul(WX_CLOUD_STRIDE));
            let mut hurricane_cloud = 0usize;
            let mut rain_precip = 0u32;
            let mut rain_found = false;
            for i in 0..num_types {
                let entry = types_base + i * WX_TYPE_STRIDE;
                let hash = *(entry as *const u32);
                if hash == HASH_AM_HURRICANE {
                    hurricane_cloud = *((entry + 0x28) as *const usize);
                } else if hash == HASH_AM_RAIN {
                    rain_precip = *((entry + 0x20) as *const u32);
                    rain_found = true;
                }
            }
            if hurricane_cloud < clouds_base
                || hurricane_cloud.saturating_add(WX_CLOUD_STRIDE) > clouds_end
                || ((hurricane_cloud - clouds_base) % WX_CLOUD_STRIDE) != 0
            {
                st.verified_failed = true;
                return Some(
                    "ViceWaves weather_fx: storm_sky desativado (ponteiro de nuvens de am_hurricane inesperado)".to_string(),
                );
            }
            let map_a = *((hurricane_cloud + WX_CLOUD_MAP_A_OFF) as *const u32);
            let map_b = *((hurricane_cloud + WX_CLOUD_MAP_B_OFF) as *const u32);
            if map_a != HASH_HURRICANE_CLOUD_A || map_b != HASH_HURRICANE_CLOUD_B {
                st.verified_failed = true;
                return Some(format!(
                    "ViceWaves weather_fx: storm_sky desativado (CloudMapA=0x{map_a:08X} CloudMapB=0x{map_b:08X})"
                ));
            }
            let targets = [
                HASH_AM_RAIN,
                HASH_AM_HEAVYRAIN,
                HASH_AM_THUNDER_STORM,
                HASH_AM_TROPICAL_STORM,
            ];
            let mut patched = 0usize;
            for i in 0..num_types {
                let entry = types_base + i * WX_TYPE_STRIDE;
                let hash = *(entry as *const u32);
                if !targets.contains(&hash) {
                    continue;
                }
                let orig_cloud = *((entry + 0x28) as *const usize);
                if orig_cloud < clouds_base
                    || orig_cloud.saturating_add(WX_CLOUD_STRIDE) > clouds_end
                {
                    continue;
                }
                let orig_slice =
                    std::slice::from_raw_parts(orig_cloud as *const u8, WX_CLOUD_STRIDE);
                let orig_arr: &[u8; WX_CLOUD_STRIDE] = match orig_slice.try_into() {
                    Ok(a) => a,
                    Err(_) => continue,
                };
                let mut copy_cloud = patch_cloud_record_for_storm_sky(orig_arr);
                let copy_ptr = copy_cloud.as_mut_ptr() as usize;
                let orig_rain = *((entry + 0x20) as *const u32);
                let patched_rain = hash == HASH_AM_THUNDER_STORM && rain_found;
                *((entry + 0x28) as *mut usize) = copy_ptr;
                if patched_rain {
                    *((entry + 0x20) as *mut u32) = rain_precip;
                }
                st.slots.push(StormSkyBackup {
                    type_ptr: entry,
                    orig_cloud,
                    orig_rain,
                    patched_rain,
                    _copy_cloud: copy_cloud,
                });
                patched += 1;
            }
            if patched > 0 {
                st.applied = true;
                Some(format!(
                    "ViceWaves weather_fx: storm_sky=ON ({patched} climas com nuvens fechadas de tempestade)"
                ))
            } else {
                st.verified_failed = true;
                Some(
                    "ViceWaves weather_fx: storm_sky desativado (nenhum clima de chuva encontrado)".to_string(),
                )
            }
        }
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        None
    }
}
const CLUB_VIDEO_LOG_CAP: usize = 16;
static CLUB_AVG_ENERGY_BITS: AtomicU32 = AtomicU32::new(0);
static CLUB_BEAT_STEP: AtomicU32 = AtomicU32::new(0);
static CLUB_VISUALS_ON: AtomicBool = AtomicBool::new(true);
/// Musica calma confirmada (nao so uma pausa curta) e desde quando o contrario vem acontecendo.
static CLUB_CALM_STEADY: AtomicBool = AtomicBool::new(false);
static CLUB_CALM_PENDING_MS: AtomicU64 = AtomicU64::new(0);
const CLUB_CALM_CONFIRM_MS: u64 = 8000;
const CLUB_LOOK_FADE_MS: u64 = 2500;
static CLUB_BEAT_LAST_MS: AtomicU64 = AtomicU64::new(0);
static CLUB_DROP_HOLD_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static CLUB_TRACK_SEQ: AtomicU32 = AtomicU32::new(0);
static CLUB_LOOK_CHANGED_MS: AtomicU64 = AtomicU64::new(0);
static CLUB_LOOK_INIT: AtomicBool = AtomicBool::new(false);
// Frame-coherent snapshot written once per game tick on the main thread and ONLY read by light/video hooks.
static CLUB_SNAP_BASS_BITS: AtomicU32 = AtomicU32::new(0);
static CLUB_SNAP_AIR_BITS: AtomicU32 = AtomicU32::new(0);
static CLUB_SNAP_BEAT_BITS: AtomicU32 = AtomicU32::new(0);
static CLUB_SNAP_AVG_BITS: AtomicU32 = AtomicU32::new(0);
static CLUB_SNAP_MOMENT: AtomicU32 = AtomicU32::new(1); // 0=Calm, 1=Groove, 2=Drop
static CLUB_SNAP_PREV_LOOK: AtomicU32 = AtomicU32::new(ClubLook::EmeraldIceSplit as u32);
static CLUB_SNAP_CUR_LOOK: AtomicU32 = AtomicU32::new(ClubLook::EmeraldIceSplit as u32);
static CLUB_SNAP_LOOK_BLEND_BITS: AtomicU32 = AtomicU32::new(0x3F80_0000); // 1.0f32
static CLUB_SNAP_ELAPSED_BITS: AtomicU32 = AtomicU32::new(0);
static CLUB_LIGHT_SEEN: AtomicU64 = AtomicU64::new(0);
static CLUB_LIGHT_RECOLORED: AtomicU64 = AtomicU64::new(0);
static CLUB_VOL_HITS: AtomicU64 = AtomicU64::new(0);
static CLUB_VFX_HITS: AtomicU64 = AtomicU64::new(0);
static CLUB_LIGHT_DIAG_CAPTURED: AtomicBool = AtomicBool::new(false);
static CLUB_LIGHT_DIAG_LOGGED: AtomicBool = AtomicBool::new(false);
static CLUB_LIGHT_DIAG_TEXT: Mutex<Option<String>> = Mutex::new(None);
static CLUB_VOL_DIAG_CAPTURED: AtomicBool = AtomicBool::new(false);
static CLUB_VOL_DIAG_LOGGED: AtomicBool = AtomicBool::new(false);
static CLUB_VOL_DIAG_TEXT: Mutex<Option<String>> = Mutex::new(None);
static CLUB_VFX_DIAG_CAPTURED: AtomicBool = AtomicBool::new(false);
static CLUB_VFX_DIAG_LOGGED: AtomicBool = AtomicBool::new(false);
static CLUB_VFX_DIAG_TEXT: Mutex<Option<String>> = Mutex::new(None);
static CLUB_MAP_ACTIVE: AtomicBool = AtomicBool::new(false);
static CLUB_MAP_READY: AtomicBool = AtomicBool::new(false);
static CLUB_MAP_END_MS: AtomicU64 = AtomicU64::new(0);
static CLUB_MAP_ENTRIES: Mutex<Vec<MappedClubLight>> = Mutex::new(Vec::new());
static CLUB_LIGHT_START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

const CLUB_MAP_MAX_ENTRIES: usize = 256;
const CLUB_MAP_CAPTURE_MS: u64 = 1500;

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum ClubZone {
    LeftBeams,
    RightBeams,
    StageOverhead,
    StairsMezzanine,
    VipLeds,
    DancefloorFill,
    BarLeds,
    BarSignAndLobby,
}

impl ClubZone {
    fn as_str(self) -> &'static str {
        match self {
            ClubZone::LeftBeams => "left_beams",
            ClubZone::RightBeams => "right_beams",
            ClubZone::StageOverhead => "stage_overhead",
            ClubZone::StairsMezzanine => "stairs_mezzanine",
            ClubZone::VipLeds => "vip_leds",
            ClubZone::DancefloorFill => "dancefloor_fill",
            ClubZone::BarLeds => "bar_leds",
            ClubZone::BarSignAndLobby => "bar_sign_and_lobby",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum ClubTimePhase {
    DayLounge,
    SunsetWarmup,
    PrimeTime,
    LateAfterhours,
}

#[inline]
fn club_time_phase(hour: i32) -> ClubTimePhase {
    match hour {
        6..=17 => ClubTimePhase::DayLounge,
        18..=21 => ClubTimePhase::SunsetWarmup,
        2..=5 => ClubTimePhase::LateAfterhours,
        _ => ClubTimePhase::PrimeTime, // 22..=23, 0..=1, or unknown (-1)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum ClubMoment {
    Calm,
    Groove,
    Drop,
}

#[inline]
fn club_moment(avg_energy: f32, _beat: f32) -> ClubMoment {
    if avg_energy >= 0.54 {
        ClubMoment::Drop
    } else if avg_energy >= 0.18 {
        ClubMoment::Groove
    } else {
        ClubMoment::Calm
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u32)]
enum ClubLook {
    AllEmerald = 0,
    AllCrimson = 1,
    AllTurquoise = 2,
    EmeraldIceSplit = 3,
    SapphireVioletSplit = 4,
    CyanMagentaSplit = 5,
    GoldCrimsonVip = 6,
    MikuSignature = 7,
    VelvetRoseSplit = 8,
    VelvetVioletRose = 9,
}

impl ClubLook {
    fn from_u32(v: u32) -> Self {
        match v {
            0 => ClubLook::AllEmerald,
            1 => ClubLook::AllCrimson,
            2 => ClubLook::AllTurquoise,
            3 => ClubLook::EmeraldIceSplit,
            4 => ClubLook::SapphireVioletSplit,
            5 => ClubLook::CyanMagentaSplit,
            6 => ClubLook::GoldCrimsonVip,
            7 => ClubLook::MikuSignature,
            8 => ClubLook::VelvetRoseSplit,
            9 => ClubLook::VelvetVioletRose,
            _ => ClubLook::EmeraldIceSplit,
        }
    }
}

#[derive(Copy, Clone, Debug)]
struct ClubLookColors {
    left: (f32, f32, f32),
    right: (f32, f32, f32),
    stage: (f32, f32, f32),
    entrance: [(f32, f32, f32); 3],
}

#[inline]
fn club_look_colors(look: ClubLook) -> ClubLookColors {
    match look {
        ClubLook::AllEmerald => ClubLookColors {
            left: (0.0, 1.0, 0.28),
            right: (0.0, 0.94, 0.24),
            stage: (0.0, 0.88, 0.42),
            entrance: [(0.0, 1.0, 0.28), (0.0, 0.85, 0.58), (0.04, 0.72, 0.18)],
        },
        ClubLook::AllCrimson => ClubLookColors {
            left: (1.0, 0.04, 0.12),
            right: (0.95, 0.03, 0.10),
            stage: (1.0, 0.14, 0.22),
            entrance: [(1.0, 0.04, 0.12), (0.92, 0.06, 0.36), (0.78, 0.02, 0.08)],
        },
        ClubLook::AllTurquoise => ClubLookColors {
            left: (0.0, 0.92, 1.0),
            right: (0.0, 0.74, 1.0),
            stage: (0.05, 1.0, 0.88),
            entrance: [(0.0, 0.92, 1.0), (0.0, 1.0, 0.78), (0.06, 0.56, 1.0)],
        },
        ClubLook::EmeraldIceSplit => ClubLookColors {
            left: (0.0, 1.0, 0.26),
            right: (0.0, 0.38, 1.0),
            stage: (0.0, 0.82, 1.0),
            entrance: [(0.0, 1.0, 0.26), (0.0, 0.82, 0.76), (0.0, 0.38, 1.0)],
        },
        ClubLook::SapphireVioletSplit => ClubLookColors {
            left: (0.06, 0.36, 1.0),
            right: (0.58, 0.10, 1.0),
            stage: (0.0, 0.78, 1.0),
            entrance: [(0.06, 0.36, 1.0), (0.58, 0.10, 1.0), (0.0, 0.78, 1.0)],
        },
        ClubLook::CyanMagentaSplit => ClubLookColors {
            left: (0.0, 0.88, 1.0),
            right: (0.92, 0.08, 0.58),
            stage: (0.38, 0.14, 1.0),
            entrance: [(0.0, 0.88, 1.0), (0.52, 0.12, 0.96), (0.92, 0.08, 0.58)],
        },
        ClubLook::GoldCrimsonVip => ClubLookColors {
            left: (1.0, 0.72, 0.06),
            right: (1.0, 0.08, 0.38),
            stage: (1.0, 0.20, 0.22),
            entrance: [(1.0, 0.72, 0.06), (1.0, 0.26, 0.14), (1.0, 0.08, 0.38)],
        },
        ClubLook::MikuSignature => ClubLookColors {
            left: (0.0, 1.0, 0.82),
            right: (1.0, 0.08, 0.58),
            stage: (0.0, 0.82, 1.0),
            entrance: [(0.0, 1.0, 0.82), (0.0, 0.78, 1.0), (1.0, 0.08, 0.58)],
        },
        ClubLook::VelvetRoseSplit => ClubLookColors {
            left: (0.95, 0.04, 0.16),
            right: (0.88, 0.08, 0.44),
            stage: (1.0, 0.18, 0.24),
            entrance: [(0.95, 0.04, 0.16), (0.88, 0.08, 0.44), (0.72, 0.03, 0.18)],
        },
        ClubLook::VelvetVioletRose => ClubLookColors {
            left: (0.56, 0.05, 0.68),
            right: (0.96, 0.05, 0.24),
            stage: (0.86, 0.08, 0.42),
            entrance: [(0.56, 0.05, 0.68), (0.86, 0.08, 0.42), (0.96, 0.05, 0.24)],
        },
    }
}

#[inline]
fn select_club_look(
    mode: u32,
    station_vibe: u32,
    track_cue: u32,
    track_seq: u32,
    is_calm: bool,
    elapsed_s: f32,
) -> ClubLook {
    let idx = track_seq as usize;
    match mode {
        2 => ClubLook::MikuSignature,
        3 => ClubLook::EmeraldIceSplit,
        4 => {
            const MONO: [ClubLook; 3] = [
                ClubLook::AllEmerald,
                ClubLook::AllCrimson,
                ClubLook::AllTurquoise,
            ];
            let step = (elapsed_s / 18.0).floor() as usize;
            MONO[step % MONO.len()]
        }
        5 => {
            const VIP: [ClubLook; 3] = [
                ClubLook::SapphireVioletSplit,
                ClubLook::CyanMagentaSplit,
                ClubLook::AllTurquoise,
            ];
            VIP[idx % VIP.len()]
        }
        6 => ClubLook::GoldCrimsonVip,
        _ => {
            // Strict Miku-only rule: MikuSignature ONLY on genuine Miku/Vocaloid tracks.
            if (1..=3).contains(&track_cue) {
                ClubLook::MikuSignature
            } else if track_cue == 6 || station_vibe == 4 {
                if is_calm {
                    const FUNK_CALM: [ClubLook; 3] = [
                        ClubLook::AllCrimson,
                        ClubLook::AllEmerald,
                        ClubLook::EmeraldIceSplit,
                    ];
                    FUNK_CALM[idx % FUNK_CALM.len()]
                } else {
                    const FUNK: [ClubLook; 4] = [
                        ClubLook::GoldCrimsonVip,
                        ClubLook::AllCrimson,
                        ClubLook::AllEmerald,
                        ClubLook::EmeraldIceSplit,
                    ];
                    FUNK[idx % FUNK.len()]
                }
            } else if station_vibe == 5 {
                const VELVET_AUTO: [ClubLook; 4] = [
                    ClubLook::AllCrimson,
                    ClubLook::VelvetRoseSplit,
                    ClubLook::GoldCrimsonVip,
                    ClubLook::VelvetVioletRose,
                ];
                VELVET_AUTO[idx % VELVET_AUTO.len()]
            } else if station_vibe == 2 {
                const VIP_AUTO: [ClubLook; 5] = [
                    ClubLook::EmeraldIceSplit,
                    ClubLook::AllTurquoise,
                    ClubLook::AllEmerald,
                    ClubLook::CyanMagentaSplit,
                    ClubLook::AllCrimson,
                ];
                VIP_AUTO[idx % VIP_AUTO.len()]
            } else if station_vibe == 3 {
                const AFTER_AUTO: [ClubLook; 4] = [
                    ClubLook::SapphireVioletSplit,
                    ClubLook::AllTurquoise,
                    ClubLook::AllCrimson,
                    ClubLook::AllEmerald,
                ];
                AFTER_AUTO[idx % AFTER_AUTO.len()]
            } else {
                // Non-Miku tracks on 13_Anime (Digimon, Dragon Ball, etc.) or default stations.
                const DEFAULT_AUTO: [ClubLook; 5] = [
                    ClubLook::AllTurquoise,
                    ClubLook::CyanMagentaSplit,
                    ClubLook::AllEmerald,
                    ClubLook::SapphireVioletSplit,
                    ClubLook::AllCrimson,
                ];
                DEFAULT_AUTO[idx % DEFAULT_AUTO.len()]
            }
        }
    }
}

pub fn notify_club_track_changed() {
    CLUB_TRACK_SEQ.fetch_add(1, Ordering::AcqRel);
}

#[inline]
fn entrance_cycle(c0: (f32, f32, f32), c1: (f32, f32, f32), c2: (f32, f32, f32), phase: f32) -> (f32, f32, f32) {
    let p = phase.rem_euclid(1.0) * 3.0;
    if p < 1.0 {
        lerp_rgb_f32(c0, c1, smoothstep(p))
    } else if p < 2.0 {
        lerp_rgb_f32(c1, c2, smoothstep(p - 1.0))
    } else {
        lerp_rgb_f32(c2, c0, smoothstep(p - 2.0))
    }
}

#[inline]
fn club_time_depth(hour: i32) -> (f32, Option<((f32, f32, f32), f32)>) {
    match club_time_phase(hour) {
        ClubTimePhase::DayLounge => (0.90, Some(((0.20, 0.85, 1.0), 0.10))),
        ClubTimePhase::SunsetWarmup => (0.96, None),
        ClubTimePhase::PrimeTime => (1.00, None),
        ClubTimePhase::LateAfterhours => (0.92, None),
    }
}

#[inline]
fn club_zone_rgb_for_looks(
    prev_look: ClubLook,
    cur_look: ClubLook,
    look_blend: f32,
    hour: i32,
    zone: ClubZone,
    elapsed_s: f32,
) -> (f32, f32, f32) {
    let a = club_look_colors(prev_look);
    let b = club_look_colors(cur_look);
    let u = look_blend.clamp(0.0, 1.0);
    let mut left = lerp_rgb_f32(a.left, b.left, u);
    let mut right = lerp_rgb_f32(a.right, b.right, u);
    let mut stage = lerp_rgb_f32(a.stage, b.stage, u);
    let mut ent0 = lerp_rgb_f32(a.entrance[0], b.entrance[0], u);
    let mut ent1 = lerp_rgb_f32(a.entrance[1], b.entrance[1], u);
    let mut ent2 = lerp_rgb_f32(a.entrance[2], b.entrance[2], u);

    if let (_, Some((tint, amt))) = club_time_depth(hour) {
        left = lerp_rgb_f32(left, tint, amt);
        right = lerp_rgb_f32(right, tint, amt);
        stage = lerp_rgb_f32(stage, tint, amt);
        ent0 = lerp_rgb_f32(ent0, tint, amt);
        ent1 = lerp_rgb_f32(ent1, tint, amt);
        ent2 = lerp_rgb_f32(ent2, tint, amt);
    }

    match zone {
        // Inside the club: rock-steady architectural colors for the whole song.
        ClubZone::LeftBeams => left,
        ClubZone::RightBeams | ClubZone::StairsMezzanine | ClubZone::VipLeds => right,
        ClubZone::StageOverhead => stage,
        ClubZone::DancefloorFill => lerp_rgb_f32(left, right, 0.5),
        // Entrance & bar: slow, smooth ~10s ambient color drift.
        ClubZone::BarSignAndLobby => entrance_cycle(ent0, ent1, ent2, elapsed_s * 0.10),
        ClubZone::BarLeds => entrance_cycle(ent0, ent1, ent2, elapsed_s * 0.10 + 0.33),
    }
}

/// Updates the single frame-coherent club lighting snapshot once per game tick (main thread).
/// Eliminates mid-frame multi-threaded worker races and runs smooth 2.5s per-song look crossfades.
pub fn tick_club_light_clock(dt_seconds: f64) {
    let dt = (dt_seconds as f32).clamp(0.001, 0.1);
    let now_ms = club_light_elapsed_ms();
    let elapsed_s = now_ms as f32 * 0.001;
    let (raw_bass, raw_air, raw_beat) = crate::player::latest_live_beat();

    let prev_bass = f32::from_bits(CLUB_SNAP_BASS_BITS.load(Ordering::Relaxed));
    let prev_air = f32::from_bits(CLUB_SNAP_AIR_BITS.load(Ordering::Relaxed));
    let prev_beat = f32::from_bits(CLUB_SNAP_BEAT_BITS.load(Ordering::Relaxed));
    let prev_avg = f32::from_bits(CLUB_AVG_ENERGY_BITS.load(Ordering::Relaxed));
    let prev_bass = if prev_bass.is_finite() { prev_bass.clamp(0.0, 1.0) } else { 0.0 };
    let prev_air = if prev_air.is_finite() { prev_air.clamp(0.0, 1.0) } else { 0.0 };
    let prev_beat = if prev_beat.is_finite() { prev_beat.clamp(0.0, 1.0) } else { 0.0 };
    let prev_avg = if prev_avg.is_finite() { prev_avg.clamp(0.0, 1.0) } else { 0.0 };

    let last_ms = CLUB_BEAT_LAST_MS.load(Ordering::Relaxed);
    let prev_moment = CLUB_SNAP_MOMENT.load(Ordering::Relaxed);

    let (bass, air, beat, avg_energy, moment) =
        if raw_bass > 0.005 || raw_air > 0.005 || raw_beat > 0.005 {
            let a_bass = (dt / 0.14).clamp(0.02, 0.45);
            let a_air = (dt / 0.18).clamp(0.02, 0.40);
            let a_beat = if raw_beat > prev_beat {
                (dt / 0.05).clamp(0.08, 0.70)
            } else {
                (dt / 0.26).clamp(0.02, 0.35)
            };
            let a_avg = (dt / 2.0).clamp(0.004, 0.12);

            let bass = (prev_bass + (raw_bass.clamp(0.0, 1.0) - prev_bass) * a_bass).clamp(0.0, 1.0);
            let air = (prev_air + (raw_air.clamp(0.0, 1.0) - prev_air) * a_air).clamp(0.0, 1.0);
            let beat = (prev_beat + (raw_beat.clamp(0.0, 1.0) - prev_beat) * a_beat).clamp(0.0, 1.0);
            let target_avg = (bass * 0.65 + air * 0.35).clamp(0.0, 1.0);
            let avg = (prev_avg + (target_avg - prev_avg) * a_avg).clamp(0.0, 1.0);

            let next_moment = match prev_moment {
                2 => {
                    let hold_until = CLUB_DROP_HOLD_UNTIL_MS.load(Ordering::Relaxed);
                    if now_ms >= hold_until && avg < 0.44 {
                        1
                    } else {
                        2
                    }
                }
                0 => {
                    if avg >= 0.20 {
                        1
                    } else {
                        0
                    }
                }
                _ => {
                    if avg >= 0.56 {
                        CLUB_DROP_HOLD_UNTIL_MS.store(now_ms.saturating_add(2500), Ordering::Relaxed);
                        2
                    } else if avg < 0.13 {
                        0
                    } else {
                        1
                    }
                }
            };

            if raw_beat > 0.55 && now_ms.saturating_sub(last_ms) >= 3800 {
                CLUB_BEAT_LAST_MS.store(now_ms, Ordering::Relaxed);
                CLUB_BEAT_STEP.fetch_add(1, Ordering::Relaxed);
            }
            (bass, air, beat, avg, next_moment)
        } else {
            let bass = 0.32 + 0.10 * (elapsed_s * 1.4).sin();
            (bass, 0.25, 0.0, 0.30, 1)
        };

    let mode = club_effective_mode();
    let station_vibe = CLUB_STATION_VIBE.load(Ordering::Relaxed);
    let track_cue = CLUB_VIDEO_CUE.load(Ordering::Relaxed);
    let track_seq = CLUB_TRACK_SEQ.load(Ordering::Relaxed);
    let (calm, calm_pending) = settle_club_calm(
        CLUB_CALM_STEADY.load(Ordering::Relaxed),
        moment == 0,
        CLUB_CALM_PENDING_MS.load(Ordering::Relaxed),
        now_ms,
    );
    CLUB_CALM_STEADY.store(calm, Ordering::Relaxed);
    CLUB_CALM_PENDING_MS.store(calm_pending, Ordering::Relaxed);
    let target_look = select_club_look(mode, station_vibe, track_cue, track_seq, calm, elapsed_s);

    if !CLUB_LOOK_INIT.swap(true, Ordering::AcqRel) {
        CLUB_SNAP_PREV_LOOK.store(target_look as u32, Ordering::Release);
        CLUB_SNAP_CUR_LOOK.store(target_look as u32, Ordering::Release);
        CLUB_LOOK_CHANGED_MS.store(now_ms.saturating_sub(CLUB_LOOK_FADE_MS), Ordering::Release);
    } else {
        let cur_look = CLUB_SNAP_CUR_LOOK.load(Ordering::Relaxed);
        // Espera a transicao em curso acabar: comecar outra no meio dava um pulo de cor.
        let fading = now_ms.saturating_sub(CLUB_LOOK_CHANGED_MS.load(Ordering::Relaxed)) < CLUB_LOOK_FADE_MS;
        if cur_look != target_look as u32 && !fading {
            CLUB_SNAP_PREV_LOOK.store(cur_look, Ordering::Release);
            CLUB_SNAP_CUR_LOOK.store(target_look as u32, Ordering::Release);
            CLUB_LOOK_CHANGED_MS.store(now_ms, Ordering::Release);
        }
    }
    let changed_ms = CLUB_LOOK_CHANGED_MS.load(Ordering::Relaxed);
    let look_blend = smoothstep((now_ms.saturating_sub(changed_ms) as f32) / CLUB_LOOK_FADE_MS as f32);

    CLUB_AVG_ENERGY_BITS.store(avg_energy.to_bits(), Ordering::Relaxed);
    CLUB_SNAP_BASS_BITS.store(bass.to_bits(), Ordering::Release);
    CLUB_SNAP_AIR_BITS.store(air.to_bits(), Ordering::Release);
    CLUB_SNAP_BEAT_BITS.store(beat.to_bits(), Ordering::Release);
    CLUB_SNAP_AVG_BITS.store(avg_energy.to_bits(), Ordering::Release);
    CLUB_SNAP_MOMENT.store(moment, Ordering::Release);
    CLUB_SNAP_LOOK_BLEND_BITS.store(look_blend.to_bits(), Ordering::Release);
    CLUB_SNAP_ELAPSED_BITS.store(elapsed_s.to_bits(), Ordering::Release);
}

#[derive(Clone, Debug)]
struct MappedClubLight {
    zone: &'static str,
    ltype: u32,
    is_corona: bool,
    x: f32,
    y: f32,
    z: f32,
    flags: u32,
    flags2: u32,
    vol_col: u32,
    orig_rgb: [f32; 3],
    orig_int: f32,
    dedup_key: (i32, i32, i32, u32, bool, &'static str),
}

#[inline]
fn in_nine1nine_bounds(x: f32, y: f32, z: f32) -> bool {
    x.is_finite()
        && y.is_finite()
        && z.is_finite()
        && (-705.0..=-664.0).contains(&x)
        && (470.0..=522.0).contains(&y)
        && (0.5..=16.0).contains(&z)
}

/// 8-zone architectural classifier inside NINE1NINE (shared between beams, LEDs, and coronas).
#[inline]
fn classify_nine1nine_zone(x: f32, y: f32, z: f32, ltype: u32) -> ClubZone {
    if y < 486.0 {
        if ltype == 4 {
            ClubZone::BarLeds
        } else {
            ClubZone::BarSignAndLobby
        }
    } else if z >= 7.8 {
        ClubZone::StageOverhead
    } else if ltype == 2 {
        if x < -680.5 {
            ClubZone::LeftBeams
        } else {
            ClubZone::RightBeams
        }
    } else if z >= 4.5 {
        ClubZone::StairsMezzanine
    } else if ltype == 4 {
        ClubZone::VipLeds
    } else {
        ClubZone::DancefloorFill
    }
}

#[inline]
fn smoothstep(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[inline]
fn lerp_rgb_f32(a: (f32, f32, f32), b: (f32, f32, f32), t: f32) -> (f32, f32, f32) {
    let u = t.clamp(0.0, 1.0);
    (
        a.0 + (b.0 - a.0) * u,
        a.1 + (b.1 - a.1) * u,
        a.2 + (b.2 - a.2) * u,
    )
}

fn record_club_map_entry(entry: MappedClubLight) {
    if !CLUB_MAP_ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    if club_light_elapsed_ms() >= CLUB_MAP_END_MS.load(Ordering::Relaxed) {
        if CLUB_MAP_ACTIVE.swap(false, Ordering::AcqRel) {
            CLUB_MAP_READY.store(true, Ordering::Release);
        }
        return;
    }
    if let Ok(mut list) = CLUB_MAP_ENTRIES.try_lock() {
        if list.len() >= CLUB_MAP_MAX_ENTRIES {
            return;
        }
        if !list.iter().any(|e| e.dedup_key == entry.dedup_key) {
            list.push(entry);
        }
    }
}

pub fn start_club_light_map_capture() {
    if let Ok(mut list) = CLUB_MAP_ENTRIES.lock() {
        list.clear();
    }
    CLUB_MAP_READY.store(false, Ordering::Release);
    CLUB_MAP_END_MS.store(
        club_light_elapsed_ms().saturating_add(CLUB_MAP_CAPTURE_MS),
        Ordering::Release,
    );
    CLUB_MAP_ACTIVE.store(true, Ordering::Release);
}

pub fn take_completed_club_light_map_json() -> Option<(String, String)> {
    if CLUB_MAP_ACTIVE.load(Ordering::Relaxed)
        && club_light_elapsed_ms() >= CLUB_MAP_END_MS.load(Ordering::Relaxed)
    {
        if CLUB_MAP_ACTIVE.swap(false, Ordering::AcqRel) {
            CLUB_MAP_READY.store(true, Ordering::Release);
        }
    }
    if !CLUB_MAP_READY.swap(false, Ordering::AcqRel) {
        return None;
    }
    let mut entries = CLUB_MAP_ENTRIES.lock().ok()?;
    entries.sort_by(|a, b| {
        (
            a.zone,
            a.is_corona,
            a.ltype,
            (a.x * 10.0) as i32,
            (a.y * 10.0) as i32,
            (a.z * 10.0) as i32,
        )
            .cmp(&(
                b.zone,
                b.is_corona,
                b.ltype,
                (b.x * 10.0) as i32,
                (b.y * 10.0) as i32,
                (b.z * 10.0) as i32,
            ))
    });
    let mut counts: std::collections::BTreeMap<&'static str, usize> =
        std::collections::BTreeMap::new();
    for e in entries.iter() {
        *counts.entry(e.zone).or_insert(0) += 1;
    }
    let counts_json: String = counts
        .iter()
        .map(|(k, v)| format!("\"{k}\":{v}"))
        .collect::<Vec<_>>()
        .join(",");
    let lights_json: String = entries
        .iter()
        .map(|e| {
            format!(
                "{{\"zone\":\"{}\",\"ltype\":{},\"is_corona\":{},\"pos\":[{:.2},{:.2},{:.2}],\"flags\":\"0x{:X}\",\"flags2\":\"0x{:X}\",\"vol_col\":\"0x{:08X}\",\"orig_rgb\":[{:.3},{:.3},{:.3}],\"orig_int\":{:.1}}}",
                e.zone,
                e.ltype,
                e.is_corona,
                e.x,
                e.y,
                e.z,
                e.flags,
                e.flags2,
                e.vol_col,
                e.orig_rgb[0],
                e.orig_rgb[1],
                e.orig_rgb[2],
                e.orig_int
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let total = entries.len();
    let json = format!(
        "{{\"club\":\"NINE1NINE\",\"total\":{total},\"counts_by_zone\":{{{counts_json}}},\"lights\":[{lights_json}]}}\n"
    );
    let summary = format!(
        "ViceWaves club_light_map: {total} luzes/coronas mapeadas ({}) -> scripts/nine1nine_lights_map.json",
        counts
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    Some((json, summary))
}

#[inline]
fn club_light_elapsed_ms() -> u64 {
    CLUB_LIGHT_START
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as u64
}

/// Pure-Rust NINE1NINE volumetric/scene light override using the Architectural Lighting Director.
#[allow(clippy::too_many_arguments)]
fn compute_club_light_override(
    mode: u32,
    hour: i32,
    prev_look: ClubLook,
    cur_look: ClubLook,
    look_blend: f32,
    x: f32,
    y: f32,
    z: f32,
    orig_r: f32,
    orig_g: f32,
    orig_b: f32,
    orig_int: f32,
    ltype: u32,
    bass: f32,
    beat: f32,
    avg_energy: f32,
    elapsed_s: f32,
) -> Option<(f32, f32, f32, f32)> {
    if mode == 0 {
        return None;
    }
    if !(orig_r.is_finite()
        && orig_g.is_finite()
        && orig_b.is_finite()
        && orig_int.is_finite())
    {
        return None;
    }
    if !in_nine1nine_bounds(x, y, z) {
        return None;
    }
    let moment = club_moment(avg_energy, beat);
    let zone = classify_nine1nine_zone(x, y, z, ltype);
    let (nr, ng, nb) = club_zone_rgb_for_looks(prev_look, cur_look, look_blend, hour, zone, elapsed_s);
    let peak = orig_r.max(orig_g).max(orig_b).clamp(0.45, 1.0);
    let (time_scale, _) = club_time_depth(hour);
    let new_int = if orig_int > 0.0 {
        let breath = match moment {
            ClubMoment::Calm => 0.94 + 0.05 * (elapsed_s * 1.1).sin(),
            ClubMoment::Groove => 0.95 + 0.12 * bass + 0.06 * beat,
            ClubMoment::Drop => 0.97 + 0.16 * bass + 0.10 * beat,
        };
        orig_int * breath * time_scale
    } else {
        orig_int
    };
    Some((nr * peak, ng * peak, nb * peak, new_int))
}

#[inline]
fn pack_color32_abgr(r: f32, g: f32, b: f32, alpha: u8) -> u32 {
    let r_u8 = (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let g_u8 = (g.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let b_u8 = (b.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    r_u8 | (g_u8 << 8) | (b_u8 << 16) | ((alpha as u32) << 24)
}

#[allow(clippy::too_many_arguments)]
fn compute_club_corona_color32(
    mode: u32,
    hour: i32,
    prev_look: ClubLook,
    cur_look: ClubLook,
    look_blend: f32,
    x: f32,
    y: f32,
    z: f32,
    color32: u32,
    elapsed_s: f32,
) -> Option<u32> {
    if mode == 0 || !in_nine1nine_bounds(x, y, z) {
        return None;
    }
    let alpha = ((color32 >> 24) & 0xFF) as u8;
    let corona_ltype = if y >= 486.0 && z >= 4.8 { 2 } else { 1 };
    let zone = classify_nine1nine_zone(x, y, z, corona_ltype);
    let (nr, ng, nb) = club_zone_rgb_for_looks(prev_look, cur_look, look_blend, hour, zone, elapsed_s);
    Some(pack_color32_abgr(nr, ng, nb, alpha))
}

pub fn set_club_visuals_enabled(on: bool) {
    CLUB_VISUALS_ON.store(on, Ordering::Release);
}

/// Modo em vigor: 0 (original do jogo) com o F8 em OFF ou com o ViceWaves desligado.
#[inline]
fn club_effective_mode() -> u32 {
    if CLUB_VISUALS_ON.load(Ordering::Relaxed) {
        CLUB_LIGHT_MODE.load(Ordering::Relaxed)
    } else {
        0
    }
}

/// So troca entre calmo e agitado depois de `CLUB_CALM_CONFIRM_MS` seguidos: a pausa antes do
/// drop trocava a cor da pista e o video no meio da musica. Devolve `(calmo, pendente_desde)`.
fn settle_club_calm(steady: bool, now_calm: bool, pending_since: u64, now_ms: u64) -> (bool, u64) {
    if now_calm == steady {
        (steady, 0)
    } else if pending_since == 0 {
        (steady, now_ms.max(1))
    } else if now_ms.saturating_sub(pending_since) >= CLUB_CALM_CONFIRM_MS {
        (now_calm, 0)
    } else {
        (steady, pending_since)
    }
}

pub fn set_club_light_mode(mode: u32) {
    CLUB_LIGHT_MODE.store(mode.min(6), Ordering::Release);
}

pub fn set_club_game_hour(hour: i32) {
    let clamped = if hour < 0 { -1 } else { hour.clamp(0, 23) };
    CLUB_GAME_HOUR.store(clamped, Ordering::Release);
}

pub fn set_club_station_vibe(vibe: u32) {
    CLUB_STATION_VIBE.store(vibe.min(4), Ordering::Release);
}

pub fn set_club_video_cue(cue: u32) {
    CLUB_VIDEO_CUE.store(cue.min(6), Ordering::Release);
}

fn push_club_video_log(msg: String) {
    if let Ok(mut q) = CLUB_VIDEO_LOG_QUEUE.try_lock() {
        if q.len() < CLUB_VIDEO_LOG_CAP {
            q.push(msg);
        }
    }
}

pub fn drain_club_video_logs() -> Vec<String> {
    if let Ok(mut q) = CLUB_VIDEO_LOG_QUEUE.try_lock() {
        if q.is_empty() {
            return Vec::new();
        }
        std::mem::take(&mut *q)
    } else {
        Vec::new()
    }
}

fn classify_club_screen_name(name: &str) -> Option<usize> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("dn03b_clb_1_main") || lower == "main" {
        Some(0)
    } else if lower.contains("dn03b_clb_1_dj") || lower == "dj" {
        Some(1)
    } else if lower.contains("dn03b_clb_1_small") || lower == "small" {
        Some(2)
    } else if lower.contains("dn03b_clb_1_outside") || lower == "outside" {
        Some(3)
    } else {
        None
    }
}

fn classify_club_theme_key(key: &str) -> Option<usize> {
    match key.to_ascii_lowercase().as_str() {
        "stock_club" | "stock" | "default" | "full" => Some(0),
        "anime_miku" | "miku" => Some(1),
        "anime_mesmerizer" | "mesmerizer" => Some(2),
        "anime_beam" | "beam" => Some(3),
        "vip_neon" | "vip" | "verde_azul" => Some(4),
        "afterhours" | "after" => Some(5),
        "baile_funk" | "funk" => Some(6),
        _ => None,
    }
}

fn club_theme_name(theme: usize) -> &'static str {
    match theme {
        1 => "anime_miku",
        2 => "anime_mesmerizer",
        3 => "anime_beam",
        4 => "vip_neon",
        5 => "afterhours",
        6 => "baile_funk",
        _ => "stock_club",
    }
}

#[inline]
fn resolve_active_club_video_theme(
    lights_mode: u32,
    track_cue: u32,
    track_seq: u32,
    is_calm: bool,
    look: ClubLook,
) -> usize {
    match lights_mode {
        0 => 0,
        2 => {
            if (1..=3).contains(&track_cue) {
                track_cue as usize
            } else {
                1
            }
        }
        3 => 4,
        5 => {
            if track_seq % 2 == 0 {
                5
            } else {
                0
            }
        }
        6 => 6,
        _ => {
            // Strict Miku-only rule: Miku clips ONLY play on genuine Miku/Vocaloid tracks.
            if lights_mode == 1 && (1..=3).contains(&track_cue) {
                return track_cue as usize;
            }
            match look {
                ClubLook::AllCrimson | ClubLook::VelvetRoseSplit | ClubLook::VelvetVioletRose => 0,
                ClubLook::AllTurquoise => {
                    if track_seq % 2 == 0 {
                        0
                    } else {
                        4
                    }
                }
                ClubLook::AllEmerald | ClubLook::EmeraldIceSplit => 4,
                ClubLook::SapphireVioletSplit | ClubLook::CyanMagentaSplit => {
                    if is_calm || track_seq % 3 == 0 {
                        0
                    } else {
                        5
                    }
                }
                ClubLook::GoldCrimsonVip => {
                    if is_calm {
                        0
                    } else {
                        6
                    }
                }
                ClubLook::MikuSignature => 1,
            }
        }
    }
}

#[inline]
fn pack_chapter_range(start_frame: u32, end_frame: u32) -> u64 {
    ((start_frame as u64) << 32) | (end_frame as u64)
}

#[inline]
fn unpack_chapter_range(packed: u64) -> (u32, u32) {
    ((packed >> 32) as u32, (packed & 0xFFFF_FFFF) as u32)
}

fn resolve_club_chapter_range(slot: usize, theme: usize, total_frames: u32) -> (u32, u32) {
    if slot >= CLUB_SCREEN_COUNT || total_frames == 0 {
        return (1, total_frames);
    }
    let read_slot = |t: usize| -> Option<(u32, u32)> {
        let packed = CLUB_VIDEO_CHAPTERS[slot][t].load(Ordering::Relaxed);
        if packed == 0 {
            return None;
        }
        let (s, e) = unpack_chapter_range(packed);
        let cs = s.max(1);
        let ce = e.min(total_frames);
        if ce >= cs.saturating_add(5) {
            Some((cs, ce))
        } else {
            None
        }
    };
    if let Some(r) = read_slot(theme.min(CLUB_THEME_COUNT - 1)) {
        return r;
    }
    if matches!(theme, 2 | 3) {
        if let Some(r) = read_slot(1) {
            return r;
        }
    }
    if let Some(r) = read_slot(0) {
        return r;
    }
    (1, total_frames)
}

#[inline]
fn should_seek_club_chapter(
    cur_frame: u32,
    start_frame: u32,
    end_frame: u32,
    total_frames: u32,
    pending_goto: u32,
) -> Option<u32> {
    if pending_goto != 0 || total_frames < 5 || cur_frame == 0 || cur_frame == u32::MAX {
        return None;
    }
    if start_frame <= 1 && end_frame >= total_frames {
        if cur_frame >= total_frames {
            return Some(1);
        }
        return None;
    }
    if cur_frame < start_frame || cur_frame >= end_frame {
        Some(start_frame.max(1))
    } else {
        None
    }
}

pub fn load_club_video_manifest(path: &std::path::Path) -> Result<usize, String> {
    for row in &CLUB_VIDEO_CHAPTERS {
        for cell in row {
            cell.store(0, Ordering::Release);
        }
    }
    if !path.is_file() {
        return Ok(0);
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("leitura falhou: {e}"))?;
    let val: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("JSON invalido: {e}"))?;
    let Some(screens) = val.get("screens").and_then(|s| s.as_object()) else {
        return Err("campo 'screens' ausente".into());
    };
    let mut loaded = 0usize;
    for (scr_name, themes_val) in screens {
        let Some(slot) = classify_club_screen_name(scr_name) else {
            continue;
        };
        let Some(themes) = themes_val.as_object() else {
            continue;
        };
        for (theme_key, range_val) in themes {
            let Some(theme_idx) = classify_club_theme_key(theme_key) else {
                continue;
            };
            let Some(arr) = range_val.as_array() else {
                continue;
            };
            if arr.len() < 2 {
                continue;
            }
            let (Some(start), Some(end)) = (arr[0].as_u64(), arr[1].as_u64()) else {
                continue;
            };
            if start >= 1 && end >= start + 5 && end <= u32::MAX as u64 {
                CLUB_VIDEO_CHAPTERS[slot][theme_idx]
                    .store(pack_chapter_range(start as u32, end as u32), Ordering::Release);
                loaded += 1;
            }
        }
    }
    for last in &CLUB_MOVIE_LAST_THEME {
        last.store(u32::MAX, Ordering::Release);
    }
    Ok(loaded)
}

pub fn club_light_diag_line() -> Option<String> {
    if !CLUB_LIGHT_DIAG_LOGGED.load(Ordering::Acquire)
        && CLUB_LIGHT_DIAG_CAPTURED.load(Ordering::Acquire)
    {
        if let Some(msg) = CLUB_LIGHT_DIAG_TEXT.try_lock().ok().and_then(|mut g| g.take()) {
            CLUB_LIGHT_DIAG_LOGGED.store(true, Ordering::Release);
            return Some(msg);
        }
    }
    if !CLUB_VOL_DIAG_LOGGED.load(Ordering::Acquire)
        && CLUB_VOL_DIAG_CAPTURED.load(Ordering::Acquire)
    {
        if let Some(msg) = CLUB_VOL_DIAG_TEXT.try_lock().ok().and_then(|mut g| g.take()) {
            CLUB_VOL_DIAG_LOGGED.store(true, Ordering::Release);
            return Some(msg);
        }
    }
    if !CLUB_VFX_DIAG_LOGGED.load(Ordering::Acquire)
        && CLUB_VFX_DIAG_CAPTURED.load(Ordering::Acquire)
    {
        if let Some(msg) = CLUB_VFX_DIAG_TEXT.try_lock().ok().and_then(|mut g| g.take()) {
            CLUB_VFX_DIAG_LOGGED.store(true, Ordering::Release);
            return Some(msg);
        }
    }
    None
}
/// Global current ring-buffer frame index (`u32`, guarded `< 4`) for `voice + frame_idx * 0xA0`.
const RVA_VOICE_FRAME_IDX: usize = 0x0764_E82C;
const VOICE_RING_STRIDE: usize = 0xA0;

/// IEEE 754 binary16 (`f16`) -> `f32` decoder used for RAGE voice `+0x3B4` (`vcvtps2ph`).
pub(crate) fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits & 0x8000) as u32) << 16;
    let exp = (bits >> 10) & 0x1F;
    let mant = bits & 0x03FF;
    let f_bits = if exp == 0 {
        if mant == 0 {
            sign
        } else {
            let mut m = mant as u32;
            let mut e: i32 = -14;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x03FF;
            sign | (((e + 127) as u32) << 23) | (m << 13)
        }
    } else if exp == 0x1F {
        sign | 0x7F80_0000 | ((mant as u32) << 13)
    } else {
        sign | ((((exp as i32) - 15 + 127) as u32) << 23) | ((mant as u32) << 13)
    };
    f32::from_bits(f_bits)
}

const EXPECTED_IS_MUSIC_CORE_JMP: [u8; 5] = [0xE9, 0x0B, 0x00, 0x00, 0x00];
const EXPECTED_DANCE_FIND_STATION_CALL: [u8; 5] = [0xE8, 0xD2, 0x90, 0x48, 0xFF];
const EXPECTED_GET_TRACK_JMP: [u8; 5] = [0xE9, 0x2B, 0x00, 0x00, 0x00];
const EXPECTED_IS_DANCEABLE_CALL: [u8; 5] = [0xE8, 0x5A, 0x00, 0x00, 0x00];
const EXPECTED_COND_ENT_STATION_CALL: [u8; 5] = [0xE8, 0xE3, 0x13, 0x2B, 0xFD];
const EXPECTED_QUERY_CLOSEST_ST_CALL: [u8; 5] = [0xE8, 0xA3, 0x1A, 0xDD, 0x00];
const EXPECTED_PED_DANCE_REASON_PROLOGUE: [u8; 15] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x88, 0x00, 0x00, 0x00,
];
const EXPECTED_COND_BEAT_TRACK_PROLOGUE: [u8; 15] = [
    0x56, 0x57, 0x48, 0x81, 0xEC, 0x98, 0x00, 0x00, 0x00, 0x48, 0x89, 0xD0, 0x8B, 0x51, 0x10,
];
const EXPECTED_COND_DANCEABLE_TRACK_PROLOGUE: [u8; 16] = [
    0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0x80, 0x00, 0x00, 0x00, 0x48, 0x89, 0xD3, 0x48, 0x89, 0xD1,
];
const EXPECTED_COND_TRACK_TIME_PROLOGUE: [u8; 16] = [
    0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0x80, 0x00, 0x00, 0x00, 0x48, 0x89, 0xCE, 0x48, 0x89, 0xD3,
];

/// Exact 15-byte prologue of `0x052682C0` (`audRadioEmitter::Update`, zero RIP-relative ops).
const EXPECTED_EMITTER_UPDATE_PROLOGUE: [u8; 15] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x31, 0xC0, 0x48, 0x89, 0xCE, 0x89, 0x44, 0x24, 0x24,
];

/// Exact 15-byte prologue of `0x0245C0A0` (`audRadioEmitter::GetEffectiveLinearVolume`, zero RIP-relative ops).
const EXPECTED_EMITTER_VOL_PROLOGUE: [u8; 15] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40,
];

/// All 7 `SetVoiceVolumeDb` (`0x04E63040`) sites reached inside `0x052682C0` (`audRadioEmitter::Update`)
/// across primary (`0x0042B9D0` + `vtable[0xA8]`) and secondary (`0x0042B830` + `vtable[0xB0]`) streams.
/// Muted PER-EMITTER only when that emitter's tuned station matches one of ViceWaves' wheel slots!
/// Tuple: `(rva, expected_bytes, is_jmp, is_final_boost_site)`.
const EMITTER_VOICE_SITES: [(usize, [u8; 5], bool, bool); 7] = [
    (0x0042_BB09, [0xE8, 0x32, 0x75, 0xA3, 0x04], false, false),
    (0x0517_2E93, [0xE8, 0xA8, 0x01, 0xCF, 0xFF], false, false),
    (0x0526_A1BC, [0xE8, 0x7F, 0x8E, 0xBF, 0xFF], false, false),
    (0x0245_CC6B, [0xE8, 0xD0, 0x63, 0xA0, 0x02], false, false),
    (0x0042_B95E, [0xE8, 0xDD, 0x76, 0xA3, 0x04], false, false),
    (0x01F7_3A82, [0xE9, 0xB9, 0xF5, 0xEE, 0x02], true, true),
    (0x01F7_4F57, [0xE8, 0xE4, 0xE0, 0xEE, 0x02], false, true),
];

const DANCE_GET_STATION_SITES: [(usize, [u8; 5], bool); 1] = [
    (0x00C0_4C5F, [0xE8, 0xDC, 0x43, 0xDC, 0xFF], false),
];

const FIND_EMITTER_PROLOGUES: [(usize, [u8; 19]); 3] = [
    (0x0245_F290, [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0xE8, 0x00, 0x00, 0x00]),
    (0x0031_7BE0, [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x08, 0x01, 0x00, 0x00]),
    (0x0021_9D90, [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x88, 0x00, 0x00, 0x00]),
];

const NUM_RADIO_VOICE_SITES: usize = 9;

/// Genuine frontend / car radio `SetVoiceVolumeDb` (`0x04E63040`) call/jmp sites verified in
/// GTA VI `1.0.2.1` (`COFF 0x6AF783D4`) when `MUTE_STOCK_RADIO == true` (in-car / headphones):
///   0:     `0x02455657`               — `audRadioAudioEntity` frontend loop
///   1..3:  `0x024582AE` (jmp), `0x02458456`, `0x0245863F` — frontend radio voice updates
///   4..5:  `0x0042C4DD`, `0x0042C5CE` — secondary/frontend radio voices
///   6..7:  `0x009C8EAE`, `0x009C8FE8` — frontend/ambient radio voice updates
///   8:     `0x00BEE2A6`               — active `[radio_mgr+0x958]` car/player radio stream
const RADIO_VOICE_SITES: [(usize, [u8; 5], bool); NUM_RADIO_VOICE_SITES] = [
    (0x0245_5657, [0xE8, 0xE4, 0xD9, 0xA0, 0x02], false),
    (0x0245_82AE, [0xE9, 0x8D, 0xAD, 0xA0, 0x02], true),
    (0x0245_8456, [0xE8, 0xE5, 0xAB, 0xA0, 0x02], false),
    (0x0245_863F, [0xE8, 0xFC, 0xA9, 0xA0, 0x02], false),
    (0x0042_C4DD, [0xE8, 0x5E, 0x6B, 0xA3, 0x04], false),
    (0x0042_C5CE, [0xE8, 0x6D, 0x6A, 0xA3, 0x04], false),
    (0x009C_8EAE, [0xE8, 0x8D, 0xA1, 0x49, 0x04], false),
    (0x009C_8FE8, [0xE8, 0x53, 0xA0, 0x49, 0x04], false),
    (0x00BE_E2A6, [0xE8, 0x95, 0x4D, 0x27, 0x04], false),
];

/// All 3 `call 0x0245C030` (`audRadioStation::GetGenreInfo`) sites + 2 `0x0245C590` (`IsStationPlayingMusic`)
/// sites so Talk-Radio-backed slots (`radio_wktt`, `radio_vcrr`) also enable native Dance prompts!
const GENRE_INFO_CALL_SITES: [(usize, [u8; 5], bool); 3] = [
    (0x0245_C078, [0xE8, 0xB3, 0xFF, 0xFF, 0xFF], false),
    (0x0486_4964, [0xE8, 0xC7, 0x76, 0xBF, 0xFD], false),
    (0x04AF_13B1, [0xE8, 0x7A, 0xAC, 0x96, 0xFD], false),
];

const IS_MUSIC_CALL_SITES: [(usize, [u8; 5], bool); 2] = [
    (0x04AF_136C, [0xE8, 0x1F, 0xB2, 0x96, 0xFD], false),
    (0x02FD_984E, [0xE9, 0x3D, 0x2D, 0x48, 0xFF], true),
];

/// Exact first 17 bytes of both `0x04C0BBD0` and `0x04C0BD00` (zero RIP-relative instructions):
///   push rsi; sub rsp, 0x50; mov rax, [rcx]; mov rcx, [rcx+8]; mov [rsp+0x28], rax
const EXPECTED_QUERY_PROLOGUE: [u8; 17] = [
    0x56, 0x48, 0x83, 0xEC, 0x50, 0x48, 0x8B, 0x01, 0x48, 0x8B, 0x49, 0x08, 0x48, 0x89, 0x44, 0x24,
    0x28,
];

/// Exact first 14 bytes of `0x02458A30` (`float audRadioAudioEntity::GetFrontendRadioVolumeDb(void*)`):
///   sub rsp, 0x28; cmp qword ptr [rcx+0x958], 0; jz +0x7A (returns -100.0f dB)
const EXPECTED_RADIO_VOL_PROLOGUE: [u8; 14] = [
    0x48, 0x83, 0xEC, 0x28, 0x48, 0x83, 0xB9, 0x58, 0x09, 0x00, 0x00, 0x00, 0x74, 0x7A,
];

/// Exact first 9 bytes of `0x04C08790` (`void GetEntityRadioStation(u32* outHash, const ScrGuid* ent)`).
const EXPECTED_GET_STATION_PROLOGUE: [u8; 9] = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x58, 0x48, 0x89, 0xCE];

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ScrGuid {
    pub lo: u64,
    pub hi: u64,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct ObservedReceiver {
    pub lo: u64,
    pub hi: u64,
    pub station_hash: u32,
    pub seq: u64,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct ObservedWorldEmitter {
    pub emitter_id: u64,
    pub station_hash: u32,
    pub vt_rva: u32,
    pub vt_kind: u8,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub eff_vol: f32,
    pub lpf_hz: u32,
    pub hpf_hz: u32,
    pub env_wet: f32,
    pub occ_pct: u8,
    pub eq0_hz: u16,
    pub eq0_db: f32,
    pub eq0_q: f32,
    pub eq1_hz: u16,
    pub eq1_db: f32,
    pub eq1_q: f32,
    pub is_indoor: bool,
    pub is_ours: bool,
    pub seq: u64,
}

#[derive(Debug, Default)]
struct WorldEmitterTracker {
    best_ours: Option<(ObservedWorldEmitter, Instant)>,
    best_any: Option<(ObservedWorldEmitter, Instant)>,
    next_seq: u64,
}

impl WorldEmitterTracker {
    fn update_slot(
        slot: &mut Option<(ObservedWorldEmitter, Instant)>,
        next_seq: &mut u64,
        mut em: ObservedWorldEmitter,
        min_vol: f32,
        now: Instant,
    ) {
        let valid = em.station_hash != 0
            && em.x.is_finite()
            && em.y.is_finite()
            && em.z.is_finite()
            && (em.x * em.x + em.y * em.y + em.z * em.z) > 1.0
            && em.eff_vol.is_finite();
        let active = valid && em.eff_vol > min_vol;

        if let Some((cur, cur_at)) = *slot {
            if cur.emitter_id == em.emitter_id {
                if !active {
                    *slot = None;
                } else {
                    let changed = cur.station_hash != em.station_hash
                        || cur.vt_kind != em.vt_kind
                        || (cur.eff_vol - em.eff_vol).abs() > 0.005
                        || (cur.x - em.x).abs() > 0.05
                        || (cur.y - em.y).abs() > 0.05
                        || (cur.z - em.z).abs() > 0.05
                        || cur.lpf_hz.abs_diff(em.lpf_hz) > 25
                        || cur.hpf_hz.abs_diff(em.hpf_hz) > 20
                        || (cur.env_wet - em.env_wet).abs() > 0.04
                        || cur.occ_pct.abs_diff(em.occ_pct) > 3
                        || cur.eq0_hz.abs_diff(em.eq0_hz) > 30
                        || (cur.eq0_db - em.eq0_db).abs() > 0.4
                        || cur.eq1_hz.abs_diff(em.eq1_hz) > 30
                        || (cur.eq1_db - em.eq1_db).abs() > 0.4
                        || cur.is_indoor != em.is_indoor;
                    em.seq = if changed {
                        *next_seq = next_seq.wrapping_add(1).max(1);
                        *next_seq
                    } else {
                        cur.seq
                    };
                    *slot = Some((em, now));
                }
                return;
            }
            if !active {
                return;
            }
            let expired = now.saturating_duration_since(cur_at) >= WORLD_EMITTER_REPLACE_DELAY;
            if em.eff_vol > cur.eff_vol + WORLD_EMITTER_REPLACE_MARGIN || expired {
                *next_seq = next_seq.wrapping_add(1).max(1);
                em.seq = *next_seq;
                *slot = Some((em, now));
            }
        } else if active {
            *next_seq = next_seq.wrapping_add(1).max(1);
            em.seq = *next_seq;
            *slot = Some((em, now));
        }
    }

    fn record(&mut self, em: ObservedWorldEmitter, now: Instant) {
        if em.is_ours {
            Self::update_slot(
                &mut self.best_ours,
                &mut self.next_seq,
                em,
                WORLD_EMITTER_OURS_MIN_VOL,
                now,
            );
        } else if self
            .best_ours
            .as_ref()
            .map(|(cur, _)| cur.emitter_id == em.emitter_id)
            .unwrap_or(false)
        {
            self.best_ours = None;
        }
        Self::update_slot(
            &mut self.best_any,
            &mut self.next_seq,
            em,
            WORLD_EMITTER_ANY_MIN_VOL,
            now,
        );
    }

    fn get_ours(&self, now: Instant) -> ObservedWorldEmitter {
        match self.best_ours {
            Some((em, at)) if now.saturating_duration_since(at) <= WORLD_EMITTER_EXPIRE => em,
            _ => ObservedWorldEmitter::default(),
        }
    }

    fn get_any(&self, now: Instant) -> Option<ObservedWorldEmitter> {
        match self.best_any {
            Some((em, at)) if now.saturating_duration_since(at) <= WORLD_EMITTER_EXPIRE => Some(em),
            _ => None,
        }
    }
}

static WORLD_EMITTER_TRACKER: Mutex<WorldEmitterTracker> = Mutex::new(WorldEmitterTracker {
    best_ours: None,
    best_any: None,
    next_seq: 0,
});

fn record_world_emitter(em: ObservedWorldEmitter) {
    let now = Instant::now();
    match WORLD_EMITTER_TRACKER.try_lock() {
        Ok(mut t) => t.record(em, now),
        Err(TryLockError::Poisoned(g)) => {
            let mut t = g.into_inner();
            t.record(em, now);
        }
        Err(TryLockError::WouldBlock) => {}
    }
}

pub fn latest_world_emitter() -> ObservedWorldEmitter {
    let now = Instant::now();
    let t = WORLD_EMITTER_TRACKER.lock().unwrap_or_else(|p| {
        WORLD_EMITTER_TRACKER.clear_poison();
        p.into_inner()
    });
    t.get_ours(now)
}

pub fn latest_any_world_emitter() -> Option<ObservedWorldEmitter> {
    let now = Instant::now();
    let t = WORLD_EMITTER_TRACKER.lock().unwrap_or_else(|p| {
        WORLD_EMITTER_TRACKER.clear_poison();
        p.into_inner()
    });
    t.get_any(now)
}

/// ViceWaves wheel slot hashes (up to 24). Defaults: the 4 published slots (WKTT, V-Rock,
/// Vice City FM, VCRR); the script sends the full list once the wheel is set up.
static WHEEL_HASHES: [AtomicU32; 24] = [
    AtomicU32::new(0x8AA1_5692),
    AtomicU32::new(0xC93A_6878),
    AtomicU32::new(0xF7AA_5DA0),
    AtomicU32::new(0xA7E5_57A1),
    AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0),
    AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0),
    AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0),
    AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0),
    AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0),
];

static METADATA_ACTIVE: AtomicBool = AtomicBool::new(false);
static ACTIVE_WHEEL_HASH: AtomicU32 = AtomicU32::new(0);
static DYNAMIC_SONG_HASH: AtomicU32 = AtomicU32::new(0);
static DYNAMIC_ARTIST_HASH: AtomicU32 = AtomicU32::new(0);
static MUTE_STOCK_RADIO: AtomicBool = AtomicBool::new(false);
static MUTE_WORLD_EMITTERS: AtomicBool = AtomicBool::new(false);
static LAST_BOOST_HASH: AtomicU32 = AtomicU32::new(0);
static LAST_BOOST_RAW_DB_BITS: AtomicU32 = AtomicU32::new(0x7FC0_0000);
static LAST_BOOST_OUT_DB_BITS: AtomicU32 = AtomicU32::new(0x7FC0_0000);

/// Latest outdoor club speaker boost observation `(station_hash, raw_db, out_db)`.
pub fn last_speaker_boost() -> Option<(u32, f32, f32)> {
    let hash = LAST_BOOST_HASH.load(Ordering::Acquire);
    let raw_db = f32::from_bits(LAST_BOOST_RAW_DB_BITS.load(Ordering::Relaxed));
    let out_db = f32::from_bits(LAST_BOOST_OUT_DB_BITS.load(Ordering::Relaxed));
    if hash != 0 && raw_db.is_finite() && out_db.is_finite() {
        Some((hash, raw_db, out_db))
    } else {
        None
    }
}

/// Byte que vale 1 enquanto o carrossel de radios esta aberto (jogo 1.0.2.1).
/// Achado por SpurgtFuglen (Radio Volume Control, MIT); a ideia da barra veio do RadioVolume do LoronsoDev (MIT).
const RVA_RADIO_WHEEL_OPEN: usize = 0x09E2_FF10;
/// Endereco do byte acima, 0 = jogo ainda nao reconhecido ou valor estranho (fica desligado).
static WHEEL_OPEN_ADDR: AtomicUsize = AtomicUsize::new(0);
/// Quanto o volume do carrossel muda o radio original do jogo, em dB (0 = nada muda).
static WHEEL_STOCK_DB_BITS: AtomicU32 = AtomicU32::new(0);

/// O carrossel de radios do jogo esta aberto agora?
pub fn radio_wheel_open() -> bool {
    let addr = WHEEL_OPEN_ADDR.load(Ordering::Acquire);
    if addr == 0 {
        return false;
    }
    // SAFETY: o endereco so e guardado depois de conferir a versao do jogo e o tamanho da imagem.
    match unsafe { std::ptr::read_volatile(addr as *const u8) } {
        0 => false,
        1 => true,
        _ => {
            WHEEL_OPEN_ADDR.store(0, Ordering::Release);
            false
        }
    }
}

/// Mesma curva das nossas radios (`effective_volume_for`), em dB. 100% = 0 dB.
pub fn wheel_volume_db(volume: f32) -> f32 {
    let v = volume.clamp(0.0, 1.0);
    if v <= 0.001 {
        -100.0
    } else {
        23.0 * v.log10()
    }
}

pub fn set_wheel_volume(volume: f32) {
    WHEEL_STOCK_DB_BITS.store(wheel_volume_db(volume).to_bits(), Ordering::Release);
}

/// Calibration telemetry: the frontend radio level (dB) the GAME itself wanted on its last
/// `GetFrontendRadioVolumeDb` call (radio slider + Rockstar's own mix ducking), captured even
/// while we return -100 dB to silence stock radio. `f32` bits; NaN = never observed.
static GAME_RADIO_DB_BITS: AtomicU32 = AtomicU32::new(0x7FC0_0000);
static GAME_RADIO_DB_SEQ: AtomicU64 = AtomicU64::new(0);
/// Diagnostico do medidor: chamadas ao getter, slot vazio, sem trampolim.
pub static VOL_HOOK_CALLS: AtomicU64 = AtomicU64::new(0);
pub static VOL_HOOK_EMPTY: AtomicU64 = AtomicU64::new(0);
pub static VOL_HOOK_NOTRAMP: AtomicU64 = AtomicU64::new(0);

/// Latest game-requested frontend radio level in dB and a counter that increases on every
/// observation (so callers can tell a stale value from a live one). Read-only telemetry.
pub fn game_radio_db() -> (Option<f32>, u64) {
    let v = f32::from_bits(GAME_RADIO_DB_BITS.load(Ordering::Relaxed));
    let seq = GAME_RADIO_DB_SEQ.load(Ordering::Relaxed);
    (if v.is_finite() { Some(v) } else { None }, seq)
}

static OBS_LO: AtomicU64 = AtomicU64::new(0);
static OBS_HI: AtomicU64 = AtomicU64::new(0);
static OBS_STATION_HASH: AtomicU32 = AtomicU32::new(0);
static OBS_SEQ: AtomicU64 = AtomicU64::new(0);

static INSTALLED: AtomicBool = AtomicBool::new(false);
static IMAGE_BASE: AtomicU64 = AtomicU64::new(0);
static TRAMP_PAGE: AtomicU64 = AtomicU64::new(0);
static GET_STATION_FN: AtomicU64 = AtomicU64::new(0);
static GET_GENRE_INFO_FN: AtomicU64 = AtomicU64::new(0);
static IS_PLAYING_MUSIC_FN: AtomicU64 = AtomicU64::new(0);
static CACHED_MUSIC_GENRE_INFO: AtomicU64 = AtomicU64::new(0);
static ORIG_SONG_TRAMP: AtomicU64 = AtomicU64::new(0);
static ORIG_ARTIST_TRAMP: AtomicU64 = AtomicU64::new(0);
static ORIG_GENRE_TRAMP: AtomicU64 = AtomicU64::new(0);
static ORIG_VOL_TRAMP: AtomicU64 = AtomicU64::new(0);
static ORIG_EMITTER_UPDATE_TRAMP: AtomicU64 = AtomicU64::new(0);
static ORIG_EMITTER_VOL_TRAMP: AtomicU64 = AtomicU64::new(0);
static SET_VOICE_VOL_FN: AtomicU64 = AtomicU64::new(0);
static FIND_LOUDEST_STATION_FN: AtomicU64 = AtomicU64::new(0);
static GET_STATION_BY_HASH_FN: AtomicU64 = AtomicU64::new(0);
static IS_MUSIC_CORE_IMPL_FN: AtomicU64 = AtomicU64::new(0);
static GET_CURRENT_MUSIC_TRACK_FN: AtomicU64 = AtomicU64::new(0);
static GET_ENTITY_STATION_PTR_FN: AtomicU64 = AtomicU64::new(0);
static IS_STATION_DANCEABLE_FN: AtomicU64 = AtomicU64::new(0);
static IS_TRACK_DANCE_WIN_FN: AtomicU64 = AtomicU64::new(0);
static GET_CLOSEST_STATION_FN: AtomicU64 = AtomicU64::new(0);
static CACHED_DANCE_STATION_PTR: AtomicU64 = AtomicU64::new(0);
static CACHED_ANY_MUSIC_STATION_PTR: AtomicU64 = AtomicU64::new(0);
static SONG_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
static ARTIST_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
static GENRE_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
static VOL_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
static EMITTER_UPDATE_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
static EMITTER_VOL_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
static EMITTER_VOICE_SITE_ADDRS: [AtomicU64; 7] = [
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
    AtomicU64::new(0),
];
static DANCE_FIND_ST_SITE_ADDR: AtomicU64 = AtomicU64::new(0);
static DANCE_GET_ST_SITE_ADDRS: [AtomicU64; 1] = [AtomicU64::new(0)];
static IS_MUSIC_CORE_JMP_ADDR: AtomicU64 = AtomicU64::new(0);
static GET_TRACK_JMP_ADDR: AtomicU64 = AtomicU64::new(0);
static IS_DANCEABLE_CALL_ADDR: AtomicU64 = AtomicU64::new(0);
static COND_ENT_STATION_CALL_ADDR: AtomicU64 = AtomicU64::new(0);
static QUERY_CLOSEST_ST_CALL_ADDR: AtomicU64 = AtomicU64::new(0);
static ORIG_PED_DANCE_REASON_TRAMP: AtomicU64 = AtomicU64::new(0);
static PED_DANCE_REASON_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
static ORIG_COND_BEAT_TRAMP: AtomicU64 = AtomicU64::new(0);
static COND_BEAT_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
static ORIG_COND_DANCEABLE_TRAMP: AtomicU64 = AtomicU64::new(0);
static COND_DANCEABLE_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
static ORIG_COND_TRACK_TIME_TRAMP: AtomicU64 = AtomicU64::new(0);
static COND_TRACK_TIME_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
static ORIG_FIND_EM_TRAMPS: [AtomicU64; 3] = [
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
];
static FIND_EM_TARGET_ADDRS: [AtomicU64; 3] = [
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
];
static VOICE_SITE_ADDRS: [AtomicU64; NUM_RADIO_VOICE_SITES] = [
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
];
static GENRE_SITE_ADDRS: [AtomicU64; 3] = [
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
];
static MUSIC_SITE_ADDRS: [AtomicU64; 2] = [
    AtomicU64::new(0), AtomicU64::new(0),
];
static WHEEL_PIC_COUNT: AtomicUsize = AtomicUsize::new(0);
static WHEEL_PIC_ASSETS: [AtomicU64; MAX_WHEEL_PIC_OVERRIDES] =
    [const { AtomicU64::new(0) }; MAX_WHEEL_PIC_OVERRIDES];
static WHEEL_PIC_TARGETS: [AtomicU64; MAX_WHEEL_PIC_OVERRIDES] =
    [const { AtomicU64::new(0) }; MAX_WHEEL_PIC_OVERRIDES];

pub fn set_wheel_pic_overrides(pairs: &[(u64, u64)]) {
    let mut valid = [(0u64, 0u64); MAX_WHEEL_PIC_OVERRIDES];
    let mut n = 0usize;
    for &(asset, pic) in pairs {
        if asset != 0 && pic != 0 && n < MAX_WHEEL_PIC_OVERRIDES {
            valid[n] = (asset, pic);
            n += 1;
        }
    }
    // Shrink count first if decreasing so readers never inspect cleared slots.
    let prev = WHEEL_PIC_COUNT.load(Ordering::Acquire);
    if n < prev {
        WHEEL_PIC_COUNT.store(n, Ordering::Release);
    }
    for i in 0..n {
        WHEEL_PIC_TARGETS[i].store(valid[i].1, Ordering::Release);
        WHEEL_PIC_ASSETS[i].store(valid[i].0, Ordering::Release);
    }
    for i in n..prev.min(MAX_WHEEL_PIC_OVERRIDES) {
        WHEEL_PIC_ASSETS[i].store(0, Ordering::Release);
        WHEEL_PIC_TARGETS[i].store(0, Ordering::Release);
    }
    WHEEL_PIC_COUNT.store(n, Ordering::Release);
}

#[inline]
pub fn lookup_wheel_pic_override(asset_key: u64) -> u64 {
    let n = WHEEL_PIC_COUNT.load(Ordering::Acquire).min(MAX_WHEEL_PIC_OVERRIDES);
    if n == 0 || asset_key == 0 {
        return 0;
    }
    for i in 0..n {
        if WHEEL_PIC_ASSETS[i].load(Ordering::Acquire) == asset_key {
            return WHEEL_PIC_TARGETS[i].load(Ordering::Acquire);
        }
    }
    0
}

pub fn parse_wheel_pic_binds(entries: &[String]) -> Vec<(u64, u64)> {
    let mut out = Vec::with_capacity(entries.len().min(MAX_WHEEL_PIC_OVERRIDES));
    for entry in entries {
        if out.len() >= MAX_WHEEL_PIC_OVERRIDES {
            break;
        }
        let Some((lhs, rhs)) = entry.split_once('=') else {
            continue;
        };
        let a_str = lhs.trim().trim_start_matches("0x").trim_start_matches("0X");
        let p_str = rhs.trim().trim_start_matches("0x").trim_start_matches("0X");
        if let (Ok(asset), Ok(pic)) = (u64::from_str_radix(a_str, 16), u64::from_str_radix(p_str, 16))
        {
            if asset != 0 && pic != 0 {
                out.push((asset, pic));
            }
        }
    }
    out
}

pub fn set_wheel_hashes(hashes: &[u32]) {
    for (i, slot) in WHEEL_HASHES.iter().enumerate() {
        let h = hashes.get(i).copied().unwrap_or(0);
        slot.store(h, Ordering::Relaxed);
    }
}

pub fn set_metadata_state(active: bool, station_hash: u32) {
    ACTIVE_WHEEL_HASH.store(station_hash, Ordering::Relaxed);
    METADATA_ACTIVE.store(active, Ordering::Release);
}

pub fn set_dynamic_label_hashes(song_hash: u32, artist_hash: u32) {
    DYNAMIC_SONG_HASH.store(song_hash, Ordering::Release);
    DYNAMIC_ARTIST_HASH.store(artist_hash, Ordering::Release);
}

pub fn set_mute_stock_radio(mute: bool) {
    MUTE_STOCK_RADIO.store(mute, Ordering::Release);
}

pub fn set_mute_world_emitters(mute: bool) {
    MUTE_WORLD_EMITTERS.store(mute, Ordering::Release);
}

pub fn is_mute_stock_radio() -> bool {
    MUTE_STOCK_RADIO.load(Ordering::Acquire)
}

pub fn latest_observed_receiver() -> ObservedReceiver {
    let seq1 = OBS_SEQ.load(Ordering::Acquire);
    if seq1 == 0 {
        return ObservedReceiver::default();
    }
    let lo = OBS_LO.load(Ordering::Relaxed);
    let hi = OBS_HI.load(Ordering::Relaxed);
    let station_hash = OBS_STATION_HASH.load(Ordering::Relaxed);
    let seq2 = OBS_SEQ.load(Ordering::Acquire);
    if seq1 != seq2 {
        return ObservedReceiver::default();
    }
    ObservedReceiver {
        lo,
        hi,
        station_hash,
        seq: seq1,
    }
}

fn is_our_station_hash(h: u32) -> bool {
    if h == 0 {
        return false;
    }
    for slot in &WHEEL_HASHES {
        if slot.load(Ordering::Relaxed) == h {
            return true;
        }
    }
    false
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win64 {
    use super::*;
    use std::ffi::c_void;

    const MEM_COMMIT: u32 = 0x1000;
    const MEM_RESERVE: u32 = 0x2000;
    const MEM_RELEASE: u32 = 0x8000;
    const PAGE_EXECUTE_READWRITE: u32 = 0x40;

    static UI_PIC_RESOLVE_SLOT: AtomicU64 = AtomicU64::new(0);
    static UI_PIC_RESOLVE_ORIG: AtomicU64 = AtomicU64::new(0);
    static UI_PIC_GATE1_SLOT: AtomicU64 = AtomicU64::new(0);
    static UI_PIC_GATE1_ORIG: AtomicU64 = AtomicU64::new(0);
    static UI_PIC_GATE2_SLOT: AtomicU64 = AtomicU64::new(0);
    static UI_PIC_GATE2_ORIG: AtomicU64 = AtomicU64::new(0);

    type GetStationFn = unsafe extern "C" fn(*mut u32, *const ScrGuid);
    type QueryLabelFn = unsafe extern "C" fn(*const ScrGuid) -> u32;
    type GetRadioVolDbFn = unsafe extern "C" fn(*const u8) -> f32;
    type SetVoiceVolDbFn = unsafe extern "C" fn(*mut u8, f32);
    type GetStationGenreInfoFn = unsafe extern "C" fn(*const u8) -> *const u8;
    type IsStationPlayingMusicFn = unsafe extern "C" fn(*const u8, u32) -> u8;
    type EmitterEffectiveVolFn = unsafe extern "C" fn(*const u8) -> f32;
    type EmitterUpdateAudioFn = unsafe extern "C" fn(*mut u8);
    type FindLoudestStationFn = unsafe extern "C" fn(*const u8, *mut u8) -> *const u8;
    type GetStationByHashFn = unsafe extern "C" fn(*const u8, u32) -> *const u8;
    type IsMusicCoreFn = unsafe extern "C" fn(*const u8) -> u8;
    type GetCurrentMusicTrackFn = unsafe extern "C" fn(*const u8) -> *const u8;
    type GetEntityStationPtrFn = unsafe extern "C" fn(*const u8) -> *const u8;
    type IsStationDanceableFn = unsafe extern "C" fn(*const u8) -> u8;
    type IsTrackDanceWinFn = unsafe extern "C" fn(*const u8) -> u8;
    type GetClosestStationFn = unsafe extern "C" fn(*const u8, *mut u8) -> *const u8;
    type PedDanceReasonFn = unsafe extern "C" fn(*const u8, u8) -> u32;
    type CondEvalFn = unsafe extern "C" fn(*const u8, *const u8) -> u8;
    type FindEmitterFn = unsafe extern "C" fn(*const u8, *mut u8, *mut u8);
    #[allow(dead_code)]
    type _HookVoiceFn = unsafe extern "C" fn(*mut u8, f32, u32);

    #[link(name = "kernel32")]
    extern "system" {
        fn VirtualAlloc(
            lp_address: *mut c_void,
            dw_size: usize,
            fl_allocation_type: u32,
            fl_protect: u32,
        ) -> *mut c_void;
        fn VirtualFree(lp_address: *mut c_void, dw_size: usize, dw_free_type: u32) -> i32;
        fn VirtualProtect(
            lp_address: *mut c_void,
            dw_size: usize,
            fl_new_protect: u32,
            lpfl_old_protect: *mut u32,
        ) -> i32;
        fn FlushInstructionCache(
            h_process: *mut c_void,
            lp_base_address: *const c_void,
            dw_size: usize,
        ) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
    }

    fn query_entity_station(entity: *const ScrGuid) -> u32 {
        if entity.is_null() {
            return 0;
        }
        let fn_addr = GET_STATION_FN.load(Ordering::Acquire);
        if fn_addr == 0 {
            return 0;
        }
        let mut out_hash: u32 = 0;
        unsafe {
            let f: GetStationFn = std::mem::transmute(fn_addr as usize);
            f(&mut out_hash as *mut u32, entity);
        }
        out_hash
    }

    fn record_observed(entity: *const ScrGuid, station_hash: u32) {
        if entity.is_null() || station_hash == 0 {
            return;
        }
        let guid = unsafe { *entity };
        if guid.lo == 0 && guid.hi == 0 {
            return;
        }
        let prev_lo = OBS_LO.load(Ordering::Relaxed);
        let prev_hi = OBS_HI.load(Ordering::Relaxed);
        let prev_h = OBS_STATION_HASH.load(Ordering::Relaxed);
        if prev_lo != guid.lo || prev_hi != guid.hi || prev_h != station_hash {
            OBS_LO.store(guid.lo, Ordering::Relaxed);
            OBS_HI.store(guid.hi, Ordering::Relaxed);
            OBS_STATION_HASH.store(station_hash, Ordering::Relaxed);
            OBS_SEQ.fetch_add(1, Ordering::Release);
        }
    }

    unsafe extern "C" fn hook_find_song(entity: *const ScrGuid) -> u32 {
        let st_hash = query_entity_station(entity);
        if is_our_station_hash(st_hash) {
            record_observed(entity, st_hash);
            let dyn_h = DYNAMIC_SONG_HASH.load(Ordering::Acquire);
            if dyn_h != 0 {
                let active_h = ACTIVE_WHEEL_HASH.load(Ordering::Relaxed);
                if active_h == 0 || active_h == st_hash {
                    return dyn_h;
                }
            }
            if METADATA_ACTIVE.load(Ordering::Acquire) {
                let active_h = ACTIVE_WHEEL_HASH.load(Ordering::Relaxed);
                if active_h == 0 || active_h == st_hash {
                    return VW_SONG_LABEL_HASH;
                }
            }
            return 0;
        }
        let orig = ORIG_SONG_TRAMP.load(Ordering::Acquire);
        if orig != 0 {
            let f: QueryLabelFn = std::mem::transmute(orig as usize);
            return f(entity);
        }
        0
    }

    unsafe extern "C" fn hook_find_artist(entity: *const ScrGuid) -> u32 {
        let st_hash = query_entity_station(entity);
        if is_our_station_hash(st_hash) {
            record_observed(entity, st_hash);
            let dyn_h = DYNAMIC_ARTIST_HASH.load(Ordering::Acquire);
            if dyn_h != 0 {
                let active_h = ACTIVE_WHEEL_HASH.load(Ordering::Relaxed);
                if active_h == 0 || active_h == st_hash {
                    return dyn_h;
                }
            }
            if METADATA_ACTIVE.load(Ordering::Acquire) {
                let active_h = ACTIVE_WHEEL_HASH.load(Ordering::Relaxed);
                if active_h == 0 || active_h == st_hash {
                    return VW_ARTIST_LABEL_HASH;
                }
            }
            return 0;
        }
        let orig = ORIG_ARTIST_TRAMP.load(Ordering::Acquire);
        if orig != 0 {
            let f: QueryLabelFn = std::mem::transmute(orig as usize);
            return f(entity);
        }
        0
    }

    /// Reads `genre_info*` (`[station + 0x380]`) from `radio_vice_city_fm` (`0xF7AA5DA0`) or
    /// `radio_v_rock` (`0xC93A6878`) in `g_RadioAudioEntity` so Talk-Radio-backed ViceWaves slots
    /// (`radio_wktt`, `radio_vcrr`) also enable native Dance prompts everywhere!
    unsafe fn resolve_danceable_music_genre_info() -> usize {
        let cached = CACHED_MUSIC_GENRE_INFO.load(Ordering::Acquire) as usize;
        if cached != 0 {
            return cached;
        }
        let base = IMAGE_BASE.load(Ordering::Acquire) as usize;
        if base == 0 {
            return 0;
        }
        let radio_mgr = *((base + RVA_G_RADIO_AUDIO_ENTITY) as *const usize);
        if radio_mgr == 0 {
            return 0;
        }
        let count = (*((radio_mgr + 0x840) as *const u32)).min(64) as usize;
        let mut fallback: usize = 0;
        for i in 0..count {
            let st = *((radio_mgr + 0x40 + i * 8) as *const usize);
            if st == 0 {
                continue;
            }
            let name_info = *((st + 0x360) as *const usize);
            let genre_info = *((st + 0x380) as *const usize);
            if name_info == 0 || genre_info == 0 {
                continue;
            }
            let name_hash = *((name_info + 8) as *const u32);
            let genre_hash = *((genre_info + 8) as *const u32);
            if genre_hash == 0 || genre_hash == 0x5228_6504 {
                continue;
            }
            if name_hash == 0xF7AA_5DA0 || name_hash == 0xC93A_6878 {
                CACHED_MUSIC_GENRE_INFO.store(genre_info as u64, Ordering::Release);
                return genre_info;
            }
            if fallback == 0 && name_hash != 0x8AA1_5692 && name_hash != 0xA7E5_57A1 {
                fallback = genre_info;
            }
        }
        if fallback != 0 {
            CACHED_MUSIC_GENRE_INFO.store(fallback as u64, Ordering::Release);
        }
        fallback
    }

    #[inline]
    unsafe fn station_ptr_hash(station: *const u8) -> u32 {
        if station.is_null() {
            return 0;
        }
        let name_info = *((station as usize + 0x360) as *const usize);
        if name_info == 0 {
            return 0;
        }
        *((name_info + 8) as *const u32)
    }

    unsafe extern "C" fn hook_find_genre(entity: *const ScrGuid) -> u32 {
        let st_hash = query_entity_station(entity);
        if is_our_station_hash(st_hash) {
            record_observed(entity, st_hash);
            let g_info = resolve_danceable_music_genre_info();
            if g_info != 0 {
                return *((g_info + 8) as *const u32);
            }
        }
        let orig = ORIG_GENRE_TRAMP.load(Ordering::Acquire);
        if orig != 0 {
            let f: QueryLabelFn = std::mem::transmute(orig as usize);
            return f(entity);
        }
        0x5228_6504
    }

    unsafe extern "C" fn hook_station_genre_info(station: *const u8) -> *const u8 {
        if is_our_station_hash(station_ptr_hash(station)) {
            let g_info = resolve_danceable_music_genre_info();
            if g_info != 0 {
                return g_info as *const u8;
            }
        }
        let orig = GET_GENRE_INFO_FN.load(Ordering::Acquire);
        if orig != 0 {
            let f: GetStationGenreInfoFn = std::mem::transmute(orig as usize);
            return f(station);
        }
        std::ptr::null()
    }

    unsafe extern "C" fn hook_station_is_music(station: *const u8, state: u32) -> u8 {
        if is_our_station_hash(station_ptr_hash(station)) {
            return 1;
        }
        let orig = IS_PLAYING_MUSIC_FN.load(Ordering::Acquire);
        if orig != 0 {
            let f: IsStationPlayingMusicFn = std::mem::transmute(orig as usize);
            return f(station, state);
        }
        0
    }

    /// Hooks `0x02458A30` (`float audRadioAudioEntity::GetFrontendRadioVolumeDb(void*)`).
    /// When ViceWaves owns the active radio slot (or plays via F3), returns `-100.0 dB`
    /// hardware silence so stock GTA VI stations NEVER bleed underneath our custom audio!
    unsafe extern "C" fn hook_radio_volume_db(radio_mgr: *const u8) -> f32 {
        VOL_HOOK_CALLS.fetch_add(1, Ordering::Relaxed);
        if radio_mgr.is_null() {
            VOL_HOOK_EMPTY.fetch_add(1, Ordering::Relaxed);
            return -100.0f32;
        }
        // Replicate the 10-byte null check from bytes 4..14 (`cmp qword [rcx+0x958], 0; jz -100dB`)
        let slot_ptr = *(radio_mgr.add(0x958) as *const u64);
        if slot_ptr == 0 {
            VOL_HOOK_EMPTY.fetch_add(1, Ordering::Relaxed);
            return -100.0f32;
        }
        let orig = ORIG_VOL_TRAMP.load(Ordering::Acquire);
        if orig == 0 {
            VOL_HOOK_NOTRAMP.fetch_add(1, Ordering::Relaxed);
            return -100.0f32;
        }
        // Always ask the game what it wants (pure getter, same call it makes unmuted), and
        // record it for calibration — then silence it if ViceWaves owns the radio.
        let f: GetRadioVolDbFn = std::mem::transmute(orig as usize);
        let want_db = f(radio_mgr);
        if want_db.is_finite() {
            GAME_RADIO_DB_BITS.store(want_db.to_bits(), Ordering::Relaxed);
            GAME_RADIO_DB_SEQ.fetch_add(1, Ordering::Relaxed);
        }
        if MUTE_STOCK_RADIO.load(Ordering::Acquire) {
            return -100.0f32;
        }
        (want_db + f32::from_bits(WHEEL_STOCK_DB_BITS.load(Ordering::Acquire))).max(-100.0)
    }

    /// Hooks ALL 16 radio & 3D world-emitter `SetVoiceVolumeDb` (`0x04E63040`) call/jmp sites.
    /// Zero impact on engine, speech, or SFX voices! Uses `-144.0 dB` (24-bit digital zero).
    unsafe extern "C" fn hook_radio_emitter_voice_vol(voice: *mut u8, vol_db: f32, _site_idx: u32) {
        let final_db = if MUTE_STOCK_RADIO.load(Ordering::Acquire) {
            -144.0f32
        } else {
            vol_db
        };
        let orig = SET_VOICE_VOL_FN.load(Ordering::Acquire);
        if orig != 0 {
            let f: SetVoiceVolDbFn = std::mem::transmute(orig as usize);
            f(voice, final_db);
        }
    }

    thread_local! {
        static IN_MUTED_EMITTER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static EMITTER_BOOST_DB: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
        static EMITTER_BOOST_HASH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        static CAPTURED_EMITTER_VOICE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        /// Ultimo volume (dB) que o jogo pediu para essa voz, antes do nosso silencio.
        static CAPTURED_EMITTER_DB: std::cell::Cell<f32> = const { std::cell::Cell::new(f32::NAN) };
        static SAW_OUR_STATION_IN_TRACK_QUERY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Hooks `0x052682C0` (`audRadioEmitter::Update(emitter)`) so ONLY emitters tuned
    /// to a ViceWaves wheel station (`[emitter+0x1C0]`) set `IN_MUTED_EMITTER = true` while their
    /// primary and secondary voices are updated — keeping ALL original GTA VI stations 100% audible
    /// AND preserving `[emitter+0x3CC]` loudness + Dance prompt detection!
    unsafe extern "C" fn hook_emitter_update_audio(emitter: *mut u8) {
        let orig_addr = ORIG_EMITTER_UPDATE_TRAMP.load(Ordering::Acquire);
        if orig_addr == 0 {
            return;
        }
        let orig: EmitterUpdateAudioFn = std::mem::transmute(orig_addr as usize);
        if emitter.is_null() {
            orig(emitter);
            return;
        }
        let base = IMAGE_BASE.load(Ordering::Acquire) as usize;
        let vt_rva_pre = if base != 0 {
            (*(emitter as *const usize)).wrapping_sub(base)
        } else {
            0
        };
        let st = *((emitter as usize + 0x1C0) as *const *const u8);
        let st_hash = station_ptr_hash(st);
        let is_ours = is_our_station_hash(st_hash);
        let mute_all = MUTE_WORLD_EMITTERS.load(Ordering::Acquire);
        let muted = is_ours || mute_all;
        let boost_db = if muted {
            0.0
        } else {
            club_outdoor_speaker_boost_db(vt_rva_pre, st_hash) + crate::carros::street_cut_db(vt_rva_pre, emitter as usize)
        };
        let prev = IN_MUTED_EMITTER.with(|f| f.replace(muted));
        let prev_boost = EMITTER_BOOST_DB.with(|f| f.replace(boost_db));
        let prev_hash = EMITTER_BOOST_HASH.with(|f| f.replace(st_hash));
        let prev_voice = CAPTURED_EMITTER_VOICE.with(|f| f.replace(0));
        let prev_db = CAPTURED_EMITTER_DB.with(|f| f.replace(f32::NAN));
        orig(emitter);
        let voice_ptr = CAPTURED_EMITTER_VOICE.with(|f| f.replace(prev_voice));
        let voice_db = CAPTURED_EMITTER_DB.with(|f| f.replace(prev_db));
        IN_MUTED_EMITTER.with(|f| f.set(prev));
        EMITTER_BOOST_DB.with(|f| f.set(prev_boost));
        EMITTER_BOOST_HASH.with(|f| f.set(prev_hash));

        if base == 0 {
            return;
        }
        let vt = *(emitter as *const usize);
        let vt_rva = vt.wrapping_sub(base);
        // O carro tem o sistema dele (`carros.rs`); as caixas de som seguem abaixo como sempre.
        if vt_rva == crate::carros::VT_RVA_VEHICLE {
            let st_now = *((emitter as usize + 0x1C0) as *const *const u8);
            let sound = resolve_sound(base, emitter as usize + 0x338);
            crate::carros::observe(emitter as usize, station_ptr_hash(st_now), voice_db.is_finite().then_some(voice_db), sound);
            return;
        }
        let (vt_kind, x, y, z, is_indoor, mut lpf_hz, mut hpf_hz, mut env_wet) = match vt_rva {
            VT_RVA_STATIC_A | VT_RVA_STATIC_B => {
                // Struct size 0x440 verified at 0x0245CAF4; filter setters verified at 0x0245CB80.
                let pos = *((emitter as usize + 0x3F0) as *const [f32; 3]);
                let indoor = *((emitter as usize + 0x408) as *const usize) != 0;
                let raw_lpf = *((emitter as usize + 0x430) as *const u32);
                let raw_hpf = *((emitter as usize + 0x434) as *const u32);
                let raw_env = *((emitter as usize + 0x42C) as *const f32);
                let lpf = if (100..=20_000).contains(&raw_lpf) { raw_lpf } else { 0 };
                let hpf = if (1..=4_000).contains(&raw_hpf) { raw_hpf } else { 0 };
                let env = if raw_env.is_finite() && (0.0..=2.0).contains(&raw_env) {
                    raw_env
                } else {
                    0.0
                };
                (1u8, pos[0], pos[1], pos[2], indoor, lpf, hpf, env)
            }
            VT_RVA_STATIC_C => {
                let pos = *((emitter as usize + 0x3F0) as *const [f32; 3]);
                (2u8, pos[0], pos[1], pos[2], false, 0u32, 0u32, 0.0f32)
            }
            VT_RVA_DYNAMIC_PROP => {
                let ptr = *((emitter as usize + 0x3F0) as *const usize);
                if ptr == 0 {
                    return;
                }
                let pos = *(ptr as *const [f32; 3]);
                let indoor = *((ptr + 0x48) as *const usize) != 0;
                (3u8, pos[0], pos[1], pos[2], indoor, 0u32, 0u32, 0.0f32)
            }
            _ => return,
        };
        if !x.is_finite() || !y.is_finite() || !z.is_finite() || (x * x + y * y + z * z) <= 1.0 {
            return;
        }
        // Mirror live RAGE voice DSP ring-buffer slot (`0x051729D0`) for ALL emitter kinds.
        let mut occ_pct: u8 = 0;
        let (mut eq0_hz, mut eq0_db, mut eq0_q): (u16, f32, f32) = (0, 0.0, 1.0);
        let (mut eq1_hz, mut eq1_db, mut eq1_q): (u16, f32, f32) = (0, 0.0, 1.0);
        if voice_ptr != 0 {
            let frame_idx = *((base + RVA_VOICE_FRAME_IDX) as *const u32);
            if frame_idx < 4 {
                let slot = voice_ptr + (frame_idx as usize) * VOICE_RING_STRIDE;
                let v_lpf = *((slot + 0x3C4) as *const u16) as u32;
                let v_hpf = *((slot + 0x3C8) as *const u16) as u32;
                let v_env = f16_to_f32(*((slot + 0x3B4) as *const u16));
                let v_occ = *((slot + 0x3CE) as *const u8);
                if (100..=20_000).contains(&v_lpf) {
                    lpf_hz = v_lpf;
                }
                if (1..=4_000).contains(&v_hpf) {
                    hpf_hz = v_hpf;
                }
                if v_env.is_finite() && (0.0..=2.0).contains(&v_env) && v_env > env_wet {
                    env_wet = v_env;
                }
                occ_pct = v_occ.min(100);

                let sanitize_eq = |off_db: usize, off_q: usize, off_hz: usize| -> (u16, f32, f32) {
                    let db = *((slot + off_db) as *const f32);
                    let q = *((slot + off_q) as *const f32);
                    let hz = *((slot + off_hz) as *const u16);
                    if (40..=18_000).contains(&hz) && db.is_finite() && db.abs() >= 0.35 && q.is_finite() {
                        (hz, db.clamp(-18.0, 12.0), q.clamp(0.25, 10.0))
                    } else {
                        (0, 0.0, 1.0)
                    }
                };
                (eq0_hz, eq0_db, eq0_q) = sanitize_eq(0x35C, 0x360, 0x364);
                (eq1_hz, eq1_db, eq1_q) = sanitize_eq(0x36C, 0x370, 0x374);
            }
        }
        let p = *((emitter as usize + 0x3CC) as *const f32);
        let s = *((emitter as usize + 0x3D0) as *const f32);
        let mut eff_vol = 0.0f32;
        if p.is_finite() && p > 0.0 {
            eff_vol += p;
        }
        if s.is_finite() && s > 0.0 {
            eff_vol += s;
        }
        let st_after = *((emitter as usize + 0x1C0) as *const *const u8);
        let final_hash = station_ptr_hash(st_after);
        let final_is_ours = is_our_station_hash(final_hash);
        record_world_emitter(ObservedWorldEmitter {
            emitter_id: emitter as usize as u64,
            station_hash: final_hash,
            vt_rva: vt_rva as u32,
            vt_kind,
            x,
            y,
            z,
            eff_vol,
            lpf_hz,
            hpf_hz,
            env_wet,
            occ_pct,
            eq0_hz,
            eq0_db,
            eq0_q,
            eq1_hz,
            eq1_db,
            eq1_q,
            is_indoor,
            is_ours: final_is_ours,
            seq: 0,
        });
    }

    /// `0x04DA31B0`: do identificador guardado na fonte para o objeto de som (0 = nao existe).
    /// So chama se os bytes forem os da versao que conhecemos.
    unsafe fn resolve_sound(base: usize, handle: usize) -> usize {
        const RVA: usize = 0x04DA_31B0;
        const HEAD: [u8; 16] = [0x44, 0x0F, 0xB6, 0x41, 0x06, 0x44, 0x89, 0xC2, 0x83, 0xE2, 0x0F, 0x48, 0x83, 0xFA, 0x0F, 0x75];
        let addr = (base + RVA) as *const u8;
        if std::slice::from_raw_parts(addr, HEAD.len()) != HEAD {
            return 0;
        }
        let f: unsafe extern "C" fn(usize) -> usize = std::mem::transmute(addr);
        f(handle)
    }

    unsafe extern "C" fn hook_per_emitter_voice_vol(voice: *mut u8, vol_db: f32) {
        if !voice.is_null() {
            let first = CAPTURED_EMITTER_VOICE.with(|f| {
                if f.get() == 0 {
                    f.set(voice as usize);
                }
                f.get()
            });
            if first == voice as usize {
                CAPTURED_EMITTER_DB.with(|f| f.set(vol_db));
            }
        }
        let muted = IN_MUTED_EMITTER.with(|f| f.get());
        // Aqui so passa a reducao (carro dos outros); o reforco das caixas fica no gancho final.
        let cut_db = EMITTER_BOOST_DB.with(|f| f.get()).min(0.0);
        let final_db = apply_emitter_voice_db(vol_db, muted, cut_db);
        let orig = SET_VOICE_VOL_FN.load(Ordering::Acquire);
        if orig != 0 {
            let f: SetVoiceVolDbFn = std::mem::transmute(orig as usize);
            f(voice, final_db);
        }
    }

    unsafe extern "C" fn hook_per_emitter_final_voice_vol(voice: *mut u8, vol_db: f32) {
        if !voice.is_null() {
            CAPTURED_EMITTER_VOICE.with(|f| {
                if f.get() == 0 {
                    f.set(voice as usize);
                }
            });
        }
        let muted = IN_MUTED_EMITTER.with(|f| f.get());
        let boost_db = EMITTER_BOOST_DB.with(|f| f.get());
        let final_db = apply_emitter_voice_db(vol_db, muted, boost_db);
        if !muted && boost_db > 0.0 && (final_db - vol_db).abs() > 0.05 {
            let hash = EMITTER_BOOST_HASH.with(|f| f.get());
            LAST_BOOST_RAW_DB_BITS.store(vol_db.to_bits(), Ordering::Relaxed);
            LAST_BOOST_OUT_DB_BITS.store(final_db.to_bits(), Ordering::Relaxed);
            LAST_BOOST_HASH.store(hash, Ordering::Release);
        }
        let orig = SET_VOICE_VOL_FN.load(Ordering::Acquire);
        if orig != 0 {
            let f: SetVoiceVolDbFn = std::mem::transmute(orig as usize);
            f(voice, final_db);
        }
    }

    /// Hooks `0x0245C0A0` (`audRadioEmitter::GetEffectiveLinearVolume`).
    /// Because our per-emitter voice mute (`-144 dB`) zeros `[sound + 0x6A]`, this restores the
    /// emitter's real unmuted linear audibility (`[emitter + 0x3CC] + [emitter + 0x3D0]`) for
    /// ViceWaves stations so `[station + 0x634]`, `[station + 0x63C]`, `[station + 0x614]`, and
    /// native `[R2] DANÇAR` behave identically to an unmuted stock station while keeping stock audio silent.
    unsafe extern "C" fn hook_emitter_effective_vol(emitter: *const u8) -> f32 {
        let orig_addr = ORIG_EMITTER_VOL_TRAMP.load(Ordering::Acquire);
        let orig_val = if orig_addr != 0 {
            let orig: EmitterEffectiveVolFn = std::mem::transmute(orig_addr as usize);
            orig(emitter)
        } else {
            0.0
        };
        if !emitter.is_null() {
            let st = *((emitter as usize + 0x1C0) as *const *const u8);
            if is_our_station_hash(station_ptr_hash(st))
                || MUTE_WORLD_EMITTERS.load(Ordering::Acquire)
            {
                let p = *((emitter as usize + 0x3CC) as *const f32);
                let s = *((emitter as usize + 0x3D0) as *const f32);
                let mut est = 0.0f32;
                if p.is_finite() && p > 0.0 {
                    est += p;
                }
                if s.is_finite() && s > 0.0 {
                    est += s;
                }
                if est > orig_val {
                    return est;
                }
            }
        }
        orig_val
    }

    /// Verifies dynamically whether `st` currently has a live danceable music track with valid BPM `(5.0..60.0)`.
    unsafe fn is_station_danceable_now(st: *const u8) -> bool {
        if st.is_null() || *(st.add(0x614)) != 1 {
            return false;
        }
        let core_addr = IS_MUSIC_CORE_IMPL_FN.load(Ordering::Acquire);
        if core_addr != 0 {
            let is_core: IsMusicCoreFn = std::mem::transmute(core_addr as usize);
            if is_core(st) == 0 {
                return false;
            }
        }
        let track_addr = GET_CURRENT_MUSIC_TRACK_FN.load(Ordering::Acquire);
        if track_addr != 0 {
            let get_track: GetCurrentMusicTrackFn = std::mem::transmute(track_addr as usize);
            let trk = get_track(st);
            if trk.is_null() {
                return false;
            }
            let bpm_sec = *((trk as usize + 0x360) as *const f32);
            if !bpm_sec.is_finite() || bpm_sec <= 5.0 || bpm_sec >= 60.0 {
                return false;
            }
        }
        true
    }

    unsafe fn resolve_live_music_station() -> *const u8 {
        let cached = CACHED_DANCE_STATION_PTR.load(Ordering::Acquire) as *const u8;
        if is_station_danceable_now(cached) {
            return cached;
        }
        let base = IMAGE_BASE.load(Ordering::Acquire) as usize;
        if base == 0 {
            return std::ptr::null();
        }
        let radio_mgr = *((base + RVA_G_RADIO_AUDIO_ENTITY) as *const usize);
        if radio_mgr == 0 {
            return std::ptr::null();
        }
        let count = (*((radio_mgr + 0x840) as *const u32)).min(64) as usize;
        let core_addr = IS_MUSIC_CORE_IMPL_FN.load(Ordering::Acquire);
        let track_addr = GET_CURRENT_MUSIC_TRACK_FN.load(Ordering::Acquire);

        let mut best_danceable: *const u8 = std::ptr::null();
        let mut best_with_track: *const u8 = std::ptr::null();
        let mut best_music_core: *const u8 = std::ptr::null();
        let mut fallback_genre: *const u8 = std::ptr::null();
        // The game's own stations win over ours: an "ours" pick is only a placeholder until
        // a game station shows up later in the list.
        let mut with_track_is_ours = false;
        let mut music_core_is_ours = false;
        let mut genre_is_ours = false;
        let take = |slot: &mut *const u8, slot_is_ours: &mut bool, st: *const u8, is_ours: bool| {
            if slot.is_null() || (*slot_is_ours && !is_ours) {
                *slot = st;
                *slot_is_ours = is_ours;
            }
        };

        for i in 0..count {
            let st = *((radio_mgr + 0x40 + i * 8) as *const usize) as *const u8;
            if st.is_null() || *(st.add(0x614)) != 1 {
                continue;
            }
            let st_hash = station_ptr_hash(st);
            let is_ours = is_our_station_hash(st_hash);

            if is_station_danceable_now(st) {
                if !is_ours {
                    best_danceable = st;
                    break;
                }
                if best_danceable.is_null() {
                    best_danceable = st;
                }
            }

            let is_core_ok = if core_addr != 0 {
                let is_core: IsMusicCoreFn = std::mem::transmute(core_addr as usize);
                is_core(st) != 0
            } else {
                false
            };

            if is_core_ok {
                if track_addr != 0 {
                    let get_track: GetCurrentMusicTrackFn = std::mem::transmute(track_addr as usize);
                    if !get_track(st).is_null() {
                        take(&mut best_with_track, &mut with_track_is_ours, st, is_ours);
                    }
                }
                take(&mut best_music_core, &mut music_core_is_ours, st, is_ours);
            }

            let genre_info = *((st as usize + 0x380) as *const usize);
            if genre_info != 0 {
                let genre_hash = *((genre_info + 8) as *const u32);
                if genre_hash != 0 && genre_hash != 0x5228_6504 {
                    take(&mut fallback_genre, &mut genre_is_ours, st, is_ours);
                }
            }
        }

        let chosen = if !best_danceable.is_null() {
            best_danceable
        } else if !best_with_track.is_null() {
            best_with_track
        } else if !best_music_core.is_null() {
            best_music_core
        } else {
            fallback_genre
        };
        if !chosen.is_null() {
            CACHED_DANCE_STATION_PTR.store(chosen as u64, Ordering::Release);
        }
        chosen
    }

    #[inline]
    unsafe fn hook_find_emitter_common(
        idx: usize,
        station: *const u8,
        out_res: *mut u8,
        query: *mut u8,
    ) {
        let orig_addr = ORIG_FIND_EM_TRAMPS[idx].load(Ordering::Acquire);
        if orig_addr == 0 {
            return;
        }
        let orig: FindEmitterFn = std::mem::transmute(orig_addr as usize);
        if !query.is_null() && is_our_station_hash(station_ptr_hash(station)) {
            let p2d = query.add(0x2d);
            let p2e = query.add(0x2e);
            let saved_2d = *p2d;
            let saved_2e = *p2e;
            *p2d = 1;
            *p2e = 1;
            orig(station, out_res, query);
            *p2d = saved_2d;
            *p2e = saved_2e;
        } else {
            orig(station, out_res, query);
        }
    }

    unsafe extern "C" fn hook_find_emitter_0(
        station: *const u8,
        out_res: *mut u8,
        query: *mut u8,
    ) {
        hook_find_emitter_common(0, station, out_res, query);
    }

    unsafe extern "C" fn hook_find_emitter_1(
        station: *const u8,
        out_res: *mut u8,
        query: *mut u8,
    ) {
        hook_find_emitter_common(1, station, out_res, query);
    }

    unsafe extern "C" fn hook_find_emitter_2(
        station: *const u8,
        out_res: *mut u8,
        query: *mut u8,
    ) {
        hook_find_emitter_common(2, station, out_res, query);
    }

    unsafe extern "C" fn hook_dance_find_station(mgr: *const u8, query: *mut u8) -> *const u8 {
        let orig_addr = FIND_LOUDEST_STATION_FN.load(Ordering::Acquire);
        if orig_addr == 0 {
            return std::ptr::null();
        }
        let orig: FindLoudestStationFn = std::mem::transmute(orig_addr as usize);
        let st = orig(mgr, query);
        if !st.is_null() && is_our_station_hash(station_ptr_hash(st)) {
            if *(st.add(0x614)) == 1 {
                return st;
            }
            let live = resolve_live_music_station();
            if !live.is_null() {
                return live;
            }
        }
        st
    }

    unsafe fn is_talk_or_non_music_station(st: *const u8) -> bool {
        if st.is_null() {
            return true;
        }
        let genre_info = *((st as usize + 0x380) as *const usize);
        if genre_info == 0 {
            return true;
        }
        let genre_hash = *((genre_info + 8) as *const u32);
        if genre_hash == 0 || genre_hash == 0x5228_6504 {
            return true;
        }
        (*((genre_info + 1) as *const u32) & 3) == 1
    }

    unsafe fn resolve_any_music_station() -> *const u8 {
        let live = resolve_live_music_station();
        if !live.is_null() {
            return live;
        }
        let cached = CACHED_ANY_MUSIC_STATION_PTR.load(Ordering::Acquire) as *const u8;
        if !cached.is_null() {
            return cached;
        }
        let base = IMAGE_BASE.load(Ordering::Acquire) as usize;
        if base == 0 {
            return std::ptr::null();
        }
        let radio_mgr = *((base + RVA_G_RADIO_AUDIO_ENTITY) as *const usize);
        if radio_mgr == 0 {
            return std::ptr::null();
        }
        let count = (*((radio_mgr + 0x840) as *const u32)).min(64) as usize;
        let mut preferred: *const u8 = std::ptr::null();
        let mut fallback: *const u8 = std::ptr::null();
        for i in 0..count {
            let st = *((radio_mgr + 0x40 + i * 8) as *const usize) as *const u8;
            if is_talk_or_non_music_station(st) {
                continue;
            }
            let h = station_ptr_hash(st);
            if h == 0xF7AA_5DA0 || h == 0xC93A_6878 || h == 0xA7E5_57A1 {
                preferred = st;
                break;
            }
            if fallback.is_null() {
                fallback = st;
            }
        }
        let chosen = if !preferred.is_null() { preferred } else { fallback };
        if !chosen.is_null() {
            CACHED_ANY_MUSIC_STATION_PTR.store(chosen as u64, Ordering::Release);
        }
        chosen
    }

    unsafe extern "C" fn hook_dance_get_station(mgr: *const u8, station_hash: u32) -> *const u8 {
        let orig_addr = GET_STATION_BY_HASH_FN.load(Ordering::Acquire);
        let orig_st = if orig_addr != 0 {
            let orig: GetStationByHashFn = std::mem::transmute(orig_addr as usize);
            orig(mgr, station_hash)
        } else {
            std::ptr::null()
        };
        if is_our_station_hash(station_hash) {
            if !orig_st.is_null() && !is_talk_or_non_music_station(orig_st) {
                return orig_st;
            }
            let live = resolve_any_music_station();
            if !live.is_null() {
                return live;
            }
        }
        orig_st
    }

    unsafe fn is_track_danceable(trk: *const u8) -> bool {
        if trk.is_null() {
            return false;
        }
        if *((trk as usize + 0xCC) as *const u32) == 0 {
            return false;
        }
        let bpm_sec = *((trk as usize + 0x360) as *const f32);
        if !bpm_sec.is_finite() || bpm_sec <= 5.0 || bpm_sec >= 60.0 {
            return false;
        }
        let win_addr = IS_TRACK_DANCE_WIN_FN.load(Ordering::Acquire);
        if win_addr != 0 {
            let is_win: IsTrackDanceWinFn = std::mem::transmute(win_addr as usize);
            if is_win(trk) == 0 {
                return false;
            }
        }
        true
    }

    unsafe extern "C" fn hook_get_current_music_track(station: *const u8) -> *const u8 {
        let orig_addr = GET_CURRENT_MUSIC_TRACK_FN.load(Ordering::Acquire);
        if orig_addr == 0 {
            return std::ptr::null();
        }
        let orig: GetCurrentMusicTrackFn = std::mem::transmute(orig_addr as usize);
        let trk = orig(station);
        if !is_our_station_hash(station_ptr_hash(station)) {
            return trk;
        }
        SAW_OUR_STATION_IN_TRACK_QUERY.with(|f| f.set(true));
        if is_track_danceable(trk) {
            return trk;
        }
        let base = IMAGE_BASE.load(Ordering::Acquire) as usize;
        if base != 0 {
            let radio_mgr = *((base + RVA_G_RADIO_AUDIO_ENTITY) as *const usize);
            if radio_mgr != 0 {
                let count = (*((radio_mgr + 0x840) as *const u32)).min(64) as usize;
                let mut first_non_null: *const u8 = std::ptr::null();
                for i in 0..count {
                    let st = *((radio_mgr + 0x40 + i * 8) as *const usize) as *const u8;
                    if st.is_null() {
                        continue;
                    }
                    let t = orig(st);
                    if !t.is_null() {
                        if is_track_danceable(t) {
                            return t;
                        }
                        if first_non_null.is_null() {
                            first_non_null = t;
                        }
                    }
                }
                if !first_non_null.is_null() {
                    return first_non_null;
                }
            }
        }
        trk
    }

    unsafe extern "C" fn hook_is_station_danceable(station: *const u8) -> u8 {
        if is_our_station_hash(station_ptr_hash(station)) {
            return 1;
        }
        let orig_addr = IS_STATION_DANCEABLE_FN.load(Ordering::Acquire);
        if orig_addr != 0 {
            let orig: IsStationDanceableFn = std::mem::transmute(orig_addr as usize);
            return orig(station);
        }
        0
    }

    unsafe extern "C" fn hook_cond_ent_station(ent: *const u8) -> *const u8 {
        let orig_addr = GET_ENTITY_STATION_PTR_FN.load(Ordering::Acquire);
        if orig_addr == 0 {
            return std::ptr::null();
        }
        let orig: GetEntityStationPtrFn = std::mem::transmute(orig_addr as usize);
        let st = orig(ent);
        if !st.is_null() && is_our_station_hash(station_ptr_hash(st)) && is_talk_or_non_music_station(st) {
            let live = resolve_any_music_station();
            if !live.is_null() {
                return live;
            }
        }
        st
    }

    unsafe extern "C" fn hook_query_closest_station(mgr: *const u8, query: *mut u8) -> *const u8 {
        let orig_addr = GET_CLOSEST_STATION_FN.load(Ordering::Acquire);
        if orig_addr == 0 {
            return std::ptr::null();
        }
        let orig: GetClosestStationFn = std::mem::transmute(orig_addr as usize);
        let st = orig(mgr, query);
        if !st.is_null() && is_our_station_hash(station_ptr_hash(st)) && is_talk_or_non_music_station(st) {
            let live = resolve_any_music_station();
            if !live.is_null() {
                return live;
            }
        }
        st
    }

    unsafe extern "C" fn hook_ped_dance_music_reason(ped: *const u8, skip_genre: u8) -> u32 {
        let orig_addr = ORIG_PED_DANCE_REASON_TRAMP.load(Ordering::Acquire);
        if orig_addr == 0 {
            return 1;
        }
        let orig: PedDanceReasonFn = std::mem::transmute(orig_addr as usize);
        let prev = SAW_OUR_STATION_IN_TRACK_QUERY.with(|f| f.replace(false));
        let r = orig(ped, skip_genre);
        let saw = SAW_OUR_STATION_IN_TRACK_QUERY.with(|f| f.replace(prev));
        if r != 0 && saw {
            return 0;
        }
        r
    }

    unsafe extern "C" fn hook_cond_beat_track(cond: *const u8, ctx: *const u8) -> u8 {
        let orig_addr = ORIG_COND_BEAT_TRAMP.load(Ordering::Acquire);
        if orig_addr == 0 {
            return 0;
        }
        let orig: CondEvalFn = std::mem::transmute(orig_addr as usize);
        let prev = SAW_OUR_STATION_IN_TRACK_QUERY.with(|f| f.replace(false));
        let r = orig(cond, ctx);
        let saw = SAW_OUR_STATION_IN_TRACK_QUERY.with(|f| f.replace(prev));
        if r == 0 && saw {
            return 1;
        }
        r
    }

    unsafe extern "C" fn hook_cond_danceable_track(cond: *const u8, ctx: *const u8) -> u8 {
        let orig_addr = ORIG_COND_DANCEABLE_TRAMP.load(Ordering::Acquire);
        if orig_addr == 0 {
            return 0;
        }
        let orig: CondEvalFn = std::mem::transmute(orig_addr as usize);
        let prev = SAW_OUR_STATION_IN_TRACK_QUERY.with(|f| f.replace(false));
        let r = orig(cond, ctx);
        let saw = SAW_OUR_STATION_IN_TRACK_QUERY.with(|f| f.replace(prev));
        if r == 0 && saw {
            return 1;
        }
        r
    }

    unsafe extern "C" fn hook_cond_track_time(cond: *const u8, ctx: *const u8) -> u8 {
        let orig_addr = ORIG_COND_TRACK_TIME_TRAMP.load(Ordering::Acquire);
        if orig_addr == 0 {
            return 0;
        }
        let orig: CondEvalFn = std::mem::transmute(orig_addr as usize);
        let prev = SAW_OUR_STATION_IN_TRACK_QUERY.with(|f| f.replace(false));
        let r = orig(cond, ctx);
        let saw = SAW_OUR_STATION_IN_TRACK_QUERY.with(|f| f.replace(prev));
        if saw && !cond.is_null() {
            let inv = *cond.add(0x20);
            return if inv == 0 { 1 } else { 0 };
        }
        r
    }

    unsafe extern "C" fn hook_is_music_core(station: *const u8) -> u8 {
        if is_our_station_hash(station_ptr_hash(station)) {
            return 1;
        }
        let cached = CACHED_DANCE_STATION_PTR.load(Ordering::Acquire);
        if cached != 0 && station as u64 == cached {
            return 1;
        }
        let cached_any = CACHED_ANY_MUSIC_STATION_PTR.load(Ordering::Acquire);
        if cached_any != 0 && station as u64 == cached_any {
            return 1;
        }
        let orig_addr = IS_MUSIC_CORE_IMPL_FN.load(Ordering::Acquire);
        if orig_addr != 0 {
            let orig: IsMusicCoreFn = std::mem::transmute(orig_addr as usize);
            return orig(station);
        }
        0
    }

    /// Allocates one RWX page within ±1.8 GiB of `near_addr` so 5-byte `E8/E9 rel32` patches
    /// across `0x0042C4DD..0x0245CC6B` can reach our trampoline stub directly.
    unsafe fn alloc_near_rwx(near_addr: usize) -> *mut c_void {
        const STEP: usize = 0x10_0000; // 1 MiB step
        const MAX_STEPS: usize = 1800; // ±1.8 GiB search window
        let base_aligned = near_addr & !(0xFFFF);
        for i in 1..=MAX_STEPS {
            let delta = i * STEP;
            if base_aligned > delta + 0x1000_0000 {
                let p = VirtualAlloc(
                    (base_aligned - delta) as *mut c_void,
                    4096,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_EXECUTE_READWRITE,
                );
                if !p.is_null() {
                    return p;
                }
            }
            if let Some(hi) = base_aligned.checked_add(delta) {
                let p = VirtualAlloc(
                    hi as *mut c_void,
                    4096,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_EXECUTE_READWRITE,
                );
                if !p.is_null() {
                    return p;
                }
            }
        }
        VirtualAlloc(
            std::ptr::null_mut(),
            4096,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_EXECUTE_READWRITE,
        )
    }

    unsafe fn patch_rel32_branch(call_site: usize, stub_addr: usize, is_jmp: bool) -> bool {
        let rel = (stub_addr as isize) - ((call_site + 5) as isize);
        if rel < i32::MIN as isize || rel > i32::MAX as isize {
            return false;
        }
        let mut old_prot: u32 = 0;
        if VirtualProtect(call_site as *mut c_void, 5, PAGE_EXECUTE_READWRITE, &mut old_prot) == 0 {
            return false;
        }
        let dst = call_site as *mut u8;
        *dst.add(0) = if is_jmp { 0xE9 } else { 0xE8 };
        let bytes = (rel as i32).to_le_bytes();
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst.add(1), 4);
        let mut dummy: u32 = 0;
        let _ = VirtualProtect(call_site as *mut c_void, 5, old_prot, &mut dummy);
        let _ = FlushInstructionCache(GetCurrentProcess(), call_site as *const c_void, 5);
        true
    }

    unsafe fn restore_5_bytes(target_addr: usize, orig: &[u8; 5]) {
        if target_addr == 0 {
            return;
        }
        let mut old_prot: u32 = 0;
        if VirtualProtect(target_addr as *mut c_void, 5, PAGE_EXECUTE_READWRITE, &mut old_prot) != 0 {
            std::ptr::copy_nonoverlapping(orig.as_ptr(), target_addr as *mut u8, 5);
            let mut dummy: u32 = 0;
            let _ = VirtualProtect(target_addr as *mut c_void, 5, old_prot, &mut dummy);
            let _ = FlushInstructionCache(GetCurrentProcess(), target_addr as *const c_void, 5);
        }
    }

    unsafe fn write_abs_jmp(dst: *mut u8, target: usize) {
        // FF 25 00 00 00 00 <u64 target> (14 bytes, zero register clobber)
        *dst.add(0) = 0xFF;
        *dst.add(1) = 0x25;
        *dst.add(2) = 0x00;
        *dst.add(3) = 0x00;
        *dst.add(4) = 0x00;
        *dst.add(5) = 0x00;
        let bytes = (target as u64).to_le_bytes();
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst.add(6), 8);
    }

    unsafe fn patch_17_bytes(target_addr: usize, hook_addr: usize, tramp_slot: *mut u8) -> bool {
        // 1. Copy 17 original bytes into executable trampoline + jmp back to target + 17
        std::ptr::copy_nonoverlapping(target_addr as *const u8, tramp_slot, 17);
        write_abs_jmp(tramp_slot.add(17), target_addr + 17);

        // 2. Patch target prologue with 14-byte abs jmp + 3 NOPs (17 bytes total)
        let mut old_prot: u32 = 0;
        if VirtualProtect(
            target_addr as *mut c_void,
            17,
            PAGE_EXECUTE_READWRITE,
            &mut old_prot,
        ) == 0
        {
            return false;
        }
        write_abs_jmp(target_addr as *mut u8, hook_addr);
        *(target_addr as *mut u8).add(14) = 0x90;
        *(target_addr as *mut u8).add(15) = 0x90;
        *(target_addr as *mut u8).add(16) = 0x90;
        let mut dummy: u32 = 0;
        let _ = VirtualProtect(target_addr as *mut c_void, 17, old_prot, &mut dummy);
        let _ = FlushInstructionCache(GetCurrentProcess(), target_addr as *const c_void, 17);
        true
    }

    unsafe fn restore_17_bytes_with(target_addr: usize, orig: &[u8; 17]) {
        if target_addr == 0 {
            return;
        }
        let mut old_prot: u32 = 0;
        if VirtualProtect(
            target_addr as *mut c_void,
            17,
            PAGE_EXECUTE_READWRITE,
            &mut old_prot,
        ) != 0
        {
            std::ptr::copy_nonoverlapping(orig.as_ptr(), target_addr as *mut u8, 17);
            let mut dummy: u32 = 0;
            let _ = VirtualProtect(target_addr as *mut c_void, 17, old_prot, &mut dummy);
            let _ = FlushInstructionCache(GetCurrentProcess(), target_addr as *const c_void, 17);
        }
    }

    unsafe fn restore_17_bytes(target_addr: usize) {
        restore_17_bytes_with(target_addr, &EXPECTED_QUERY_PROLOGUE);
    }

    unsafe fn patch_vol_14_bytes(target_addr: usize, hook_addr: usize, tramp_slot: *mut u8) -> bool {
        // Trampoline executes `sub rsp, 0x28` (4 bytes) then jumps directly to `target_addr + 14`
        // (our Rust hook already checked `[rcx + 0x958] == 0` before calling the trampoline).
        *tramp_slot.add(0) = 0x48;
        *tramp_slot.add(1) = 0x83;
        *tramp_slot.add(2) = 0xEC;
        *tramp_slot.add(3) = 0x28;
        write_abs_jmp(tramp_slot.add(4), target_addr + 14);

        let mut old_prot: u32 = 0;
        if VirtualProtect(
            target_addr as *mut c_void,
            14,
            PAGE_EXECUTE_READWRITE,
            &mut old_prot,
        ) == 0
        {
            return false;
        }
        write_abs_jmp(target_addr as *mut u8, hook_addr);
        let mut dummy: u32 = 0;
        let _ = VirtualProtect(target_addr as *mut c_void, 14, old_prot, &mut dummy);
        let _ = FlushInstructionCache(GetCurrentProcess(), target_addr as *const c_void, 14);
        true
    }

    unsafe fn restore_14_bytes(target_addr: usize, orig: &[u8; 14]) {
        if target_addr == 0 {
            return;
        }
        let mut old_prot: u32 = 0;
        if VirtualProtect(
            target_addr as *mut c_void,
            14,
            PAGE_EXECUTE_READWRITE,
            &mut old_prot,
        ) != 0
        {
            std::ptr::copy_nonoverlapping(orig.as_ptr(), target_addr as *mut u8, 14);
            let mut dummy: u32 = 0;
            let _ = VirtualProtect(target_addr as *mut c_void, 14, old_prot, &mut dummy);
            let _ = FlushInstructionCache(GetCurrentProcess(), target_addr as *const c_void, 14);
        }
    }

    static ADD_SCENE_LIGHT_CORE_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
    static ORIG_ADD_SCENE_LIGHT_CORE_TRAMP: AtomicU64 = AtomicU64::new(0);
    static BINK_OPEN_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
    static ORIG_BINK_OPEN_TRAMP: AtomicU64 = AtomicU64::new(0);
    static BW_MOVIE_UPDATE_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
    static ORIG_BW_MOVIE_UPDATE_TRAMP: AtomicU64 = AtomicU64::new(0);
    static BW_MOVIE_DECODE_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
    static ORIG_BW_MOVIE_DECODE_TRAMP: AtomicU64 = AtomicU64::new(0);

    type BinkOpenWrapperFn =
        unsafe extern "C" fn(*mut u8, *const u8, *const u8, *const u8, u32);
    type BwMovieFn = unsafe extern "C" fn(*mut u8);

    unsafe fn match_club_screen_from_cstr(ptr: *const u8) -> Option<usize> {
        if ptr.is_null() {
            return None;
        }
        let mut buf = [0u8; 255];
        let mut len = 0usize;
        while len < buf.len() {
            let b = *ptr.add(len);
            if b == 0 {
                break;
            }
            buf[len] = b;
            len += 1;
        }
        if len == 0 {
            return None;
        }
        let s = std::str::from_utf8(&buf[..len]).ok()?;
        classify_club_screen_name(s)
    }

    unsafe fn find_tracked_club_movie_slot(bw_movie: *mut u8) -> Option<(usize, usize)> {
        if bw_movie.is_null() {
            return None;
        }
        let addr = bw_movie as u64;
        for slot in 0..CLUB_SCREEN_COUNT {
            if CLUB_MOVIE_PTRS[slot].load(Ordering::Relaxed) == addr {
                if *bw_movie.add(0x1C4) != 9 {
                    return None;
                }
                let bink = *(bw_movie.add(0x50) as *const usize);
                let tracked_bink = CLUB_MOVIE_BINKS[slot].load(Ordering::Relaxed) as usize;
                if bink != 0 && bink == tracked_bink {
                    return Some((slot, bink));
                }
                return None;
            }
        }
        None
    }

    unsafe extern "C" fn hook_bink_open_wrapper(
        bw_movie: *mut u8,
        params: *const u8,
        file_arg: *const u8,
        opts: *const u8,
        flags: u32,
    ) {
        let matched_slot = if !params.is_null() {
            match_club_screen_from_cstr(params)
                .or_else(|| match_club_screen_from_cstr(params.add(0x100)))
        } else {
            None
        };
        let orig_ptr = ORIG_BINK_OPEN_TRAMP.load(Ordering::Acquire);
        if orig_ptr != 0 {
            let orig: BinkOpenWrapperFn = std::mem::transmute(orig_ptr as usize);
            orig(bw_movie, params, file_arg, opts, flags);
        }
        // O jogo reaproveita o mesmo objeto para outros videos (TV, cena). Sem esquecer o antigo, o
        // video novo ficava preso em loop e pulava para os capitulos da boate.
        if !bw_movie.is_null() {
            for (i, ptr) in CLUB_MOVIE_PTRS.iter().enumerate() {
                if Some(i) != matched_slot && ptr.load(Ordering::Acquire) == bw_movie as u64 {
                    ptr.store(0, Ordering::Release);
                    CLUB_MOVIE_BINKS[i].store(0, Ordering::Release);
                }
            }
        }
        if let Some(slot) = matched_slot {
            if !bw_movie.is_null() {
                let bink = *(bw_movie.add(0x50) as *const usize);
                if bink != 0 {
                    let total_frames = *((bink as *const u8).add(0x08) as *const u32);
                    CLUB_MOVIE_PTRS[slot].store(bw_movie as u64, Ordering::Release);
                    CLUB_MOVIE_BINKS[slot].store(bink as u64, Ordering::Release);
                    CLUB_MOVIE_TOTAL_FRAMES[slot].store(total_frames, Ordering::Release);
                    CLUB_MOVIE_RECOVERY_LOGS[slot].store(0, Ordering::Release);
                    CLUB_MOVIE_LAST_THEME[slot].store(u32::MAX, Ordering::Release);
                    push_club_video_log(format!(
                        "ViceWaves club_video: tela {} aberta (frames={total_frames}, bink=0x{bink:X}, flags=0x{flags:X})",
                        CLUB_SCREEN_NAMES[slot]
                    ));
                }
            }
        }
    }

    unsafe extern "C" fn hook_bw_movie_update(bw_movie: *mut u8) {
        if let Some((slot, bink)) = find_tracked_club_movie_slot(bw_movie) {
            let is_playing = *bw_movie.add(0x1C7);
            let want_loop = *bw_movie.add(0x1C9);
            let reached_end = *bw_movie.add(0x1E4);
            let is_looping = *bw_movie.add(0x1E5);
            let bink_paused = *((bink as *const u8).add(0x11C) as *const u32);
            if is_playing == 0
                || want_loop == 0
                || is_looping == 0
                || reached_end != 0
                || bink_paused != 0
            {
                let cur_frame = *((bink as *const u8).add(0x10) as *const u32);
                let total_frames = *((bink as *const u8).add(0x08) as *const u32);
                *bw_movie.add(0x1C7) = 1;
                *bw_movie.add(0x1C9) = 1;
                // Leave m_isLooping stale (0) so bwMovie::Update natively calls BinkSetWillLoop(bink, 1).
                *bw_movie.add(0x1E5) = 0;
                *bw_movie.add(0x1E4) = 0;
                if CLUB_MOVIE_RECOVERY_LOGS[slot].fetch_add(1, Ordering::Relaxed) < 3 {
                    push_club_video_log(format!(
                        "ViceWaves club_video: destravou {} em {cur_frame}/{total_frames} (play={is_playing} want_loop={want_loop} loop={is_looping} end={reached_end} paused={bink_paused})",
                        CLUB_SCREEN_NAMES[slot]
                    ));
                }
            }
        }
        let orig_ptr = ORIG_BW_MOVIE_UPDATE_TRAMP.load(Ordering::Acquire);
        if orig_ptr != 0 {
            let orig: BwMovieFn = std::mem::transmute(orig_ptr as usize);
            orig(bw_movie);
        }
    }

    unsafe extern "C" fn hook_bw_movie_decode(bw_movie: *mut u8) {
        if let Some((slot, bink)) = find_tracked_club_movie_slot(bw_movie) {
            *bw_movie.add(0x1C9) = 1;
            *bw_movie.add(0x1E5) = 1;
            *bw_movie.add(0x1E4) = 0;
            let cur_frame = *((bink as *const u8).add(0x10) as *const u32);
            let total_frames = *((bink as *const u8).add(0x08) as *const u32);
            let pending_goto = *(bw_movie.add(0x1E8) as *const u32);
            let mode = club_effective_mode();
            let cue = CLUB_VIDEO_CUE.load(Ordering::Relaxed);
            let track_seq = CLUB_TRACK_SEQ.load(Ordering::Relaxed);
            let is_calm = CLUB_CALM_STEADY.load(Ordering::Relaxed);
            let cur_look = ClubLook::from_u32(CLUB_SNAP_CUR_LOOK.load(Ordering::Acquire));
            let theme = resolve_active_club_video_theme(mode, cue, track_seq, is_calm, cur_look);
            let (start_f, end_f) = resolve_club_chapter_range(slot, theme, total_frames);
            if let Some(target) =
                should_seek_club_chapter(cur_frame, start_f, end_f, total_frames, pending_goto)
            {
                *(bw_movie.add(0x1E8) as *mut u32) = target;
            }
            let prev = CLUB_MOVIE_LAST_THEME[slot].swap(theme as u32, Ordering::Relaxed);
            if prev != u32::MAX && prev != theme as u32 {
                push_club_video_log(format!(
                    "ViceWaves club_video: {} trocou tema {} -> {} (cap=[{start_f}..={end_f}]/{total_frames})",
                    CLUB_SCREEN_NAMES[slot],
                    club_theme_name(prev as usize),
                    club_theme_name(theme)
                ));
            }
        }
        let orig_ptr = ORIG_BW_MOVIE_DECODE_TRAMP.load(Ordering::Acquire);
        if orig_ptr != 0 {
            let orig: BwMovieFn = std::mem::transmute(orig_ptr as usize);
            orig(bw_movie);
        }
    }

    unsafe fn patch_14_bytes(target_addr: usize, hook_addr: usize, tramp_slot: *mut u8) -> bool {
        // Generic 14-byte copy + abs jmp back; preserves RFLAGS (required for cmp al, 9 in bwMovie::Update).
        std::ptr::copy_nonoverlapping(target_addr as *const u8, tramp_slot, 14);
        write_abs_jmp(tramp_slot.add(14), target_addr + 14);

        let mut old_prot: u32 = 0;
        if VirtualProtect(
            target_addr as *mut c_void,
            14,
            PAGE_EXECUTE_READWRITE,
            &mut old_prot,
        ) == 0
        {
            return false;
        }
        write_abs_jmp(target_addr as *mut u8, hook_addr);
        let mut dummy: u32 = 0;
        let _ = VirtualProtect(target_addr as *mut c_void, 14, old_prot, &mut dummy);
        let _ = FlushInstructionCache(GetCurrentProcess(), target_addr as *const c_void, 14);
        true
    }
    static ADD_RENDER_LIGHT_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
    static ORIG_ADD_RENDER_LIGHT_TRAMP: AtomicU64 = AtomicU64::new(0);
    static PACK_GPU_LIGHT_80_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
    static ORIG_PACK_GPU_LIGHT_80_TRAMP: AtomicU64 = AtomicU64::new(0);
    static PACK_GPU_LIGHT_200_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
    static ORIG_PACK_GPU_LIGHT_200_TRAMP: AtomicU64 = AtomicU64::new(0);
    static CORONAS_REGISTER_TARGET_ADDR: AtomicU64 = AtomicU64::new(0);
    static ORIG_CORONAS_REGISTER_TRAMP: AtomicU64 = AtomicU64::new(0);
    static ADD_VOL_LIGHT_CALL_ADDR: AtomicU64 = AtomicU64::new(0);
    static LIGHT_VFX_CALL_ADDR: AtomicU64 = AtomicU64::new(0);

    type AddSceneLightCoreFn = unsafe extern "C" fn(*mut u8, f32) -> i32;
    type AddRenderLightFn = unsafe extern "C" fn(*mut u8, f32, f32, u8);
    type PackGpuLight80Fn = unsafe extern "C" fn(*mut u8, *mut u8);
    type PackGpuLight200Fn = unsafe extern "C" fn(*mut u8, *mut u8, *const u8, *const u8);
    type CoronasRegisterFn = unsafe extern "C" fn(
        *const f32,
        f32,
        u32,
        f32,
        u64,
        u64,
        u64,
        u64,
        u64,
        u64,
        u64,
        u64,
        u64,
        u64,
    );
    type AddVolLightFn = unsafe extern "C" fn(*mut u8, u64);
    type LightVfxFn = unsafe extern "C" fn(usize, usize, *mut u8, usize);

    const SEC_COLOR_OFFSETS: [usize; 8] = [0x1D0, 0x1E0, 0x1F0, 0x200, 0x90, 0xA0, 0xB0, 0xC0];

    fn current_club_beat_state() -> (f32, f32, f32, ClubLook, ClubLook, f32, f32) {
        // Pure lock-free read of the single main-thread snapshot written by `tick_club_light_clock`.
        let bass = f32::from_bits(CLUB_SNAP_BASS_BITS.load(Ordering::Acquire));
        let beat = f32::from_bits(CLUB_SNAP_BEAT_BITS.load(Ordering::Acquire));
        let avg_energy = f32::from_bits(CLUB_SNAP_AVG_BITS.load(Ordering::Acquire));
        let prev_look = ClubLook::from_u32(CLUB_SNAP_PREV_LOOK.load(Ordering::Acquire));
        let cur_look = ClubLook::from_u32(CLUB_SNAP_CUR_LOOK.load(Ordering::Acquire));
        let look_blend = f32::from_bits(CLUB_SNAP_LOOK_BLEND_BITS.load(Ordering::Acquire));
        let elapsed_s = f32::from_bits(CLUB_SNAP_ELAPSED_BITS.load(Ordering::Acquire));
        (bass, beat, avg_energy, prev_look, cur_look, look_blend, elapsed_s)
    }

    unsafe fn apply_and_call_club_light<R, F: FnOnce() -> R>(
        light: *mut u8,
        pass_kind: u8,
        scale_intensity: bool,
        call_orig: F,
    ) -> R {
        if light.is_null() {
            return call_orig();
        }
        let x = *(light as *const f32);
        let y = *(light.add(0x04) as *const f32);
        let z = *(light.add(0x08) as *const f32);
        if !in_nine1nine_bounds(x, y, z) {
            return call_orig();
        }
        let orig_r = *(light.add(0x10) as *const f32);
        let orig_g = *(light.add(0x14) as *const f32);
        let orig_b = *(light.add(0x18) as *const f32);
        let orig_int = *(light.add(0x44) as *const f32);
        let flags = *(light.add(0x7C) as *const u32);
        let flags2 = *(light.add(0x80) as *const u32);
        let ltype = *(light.add(0x84) as *const u32);
        let orig_vol_col = *(light.add(0x308) as *const u32);

        if (pass_kind == 0 || pass_kind == 3) && CLUB_MAP_ACTIVE.load(Ordering::Relaxed) {
            let zone_str = classify_nine1nine_zone(x, y, z, ltype).as_str();
            record_club_map_entry(MappedClubLight {
                zone: zone_str,
                ltype,
                is_corona: false,
                x,
                y,
                z,
                flags,
                flags2,
                vol_col: orig_vol_col,
                orig_rgb: [orig_r, orig_g, orig_b],
                orig_int,
                dedup_key: (
                    (x * 4.0).round() as i32,
                    (y * 4.0).round() as i32,
                    (z * 4.0).round() as i32,
                    ltype,
                    false,
                    zone_str,
                ),
            });
        }

        let mode = club_effective_mode();
        if mode == 0 {
            return call_orig();
        }

        let seen = CLUB_LIGHT_SEEN.fetch_add(1, Ordering::Relaxed) + 1;
        let vol_hits = if pass_kind == 1 {
            CLUB_VOL_HITS.fetch_add(1, Ordering::Relaxed) + 1
        } else {
            CLUB_VOL_HITS.load(Ordering::Relaxed)
        };
        let vfx_hits = if pass_kind == 2 {
            CLUB_VFX_HITS.fetch_add(1, Ordering::Relaxed) + 1
        } else {
            CLUB_VFX_HITS.load(Ordering::Relaxed)
        };

        let hour = CLUB_GAME_HOUR.load(Ordering::Relaxed);
        let (bass, beat, avg_energy, prev_look, cur_look, look_blend, elapsed_s) =
            current_club_beat_state();

        if let Some((nr, ng, nb, new_int)) = compute_club_light_override(
            mode,
            hour,
            prev_look,
            cur_look,
            look_blend,
            x,
            y,
            z,
            orig_r,
            orig_g,
            orig_b,
            orig_int,
            ltype,
            bass,
            beat,
            avg_energy,
            elapsed_s,
        ) {
            let recolored = CLUB_LIGHT_RECOLORED.fetch_add(1, Ordering::Relaxed) + 1;
            let mut sec_saved: [(usize, f32, f32, f32); 4] = [(0, 0.0, 0.0, 0.0); 4];
            let mut sec_count: usize = 0;
            for &off in &SEC_COLOR_OFFSETS {
                let sr = *(light.add(off) as *const f32);
                let sg = *(light.add(off + 4) as *const f32);
                let sb = *(light.add(off + 8) as *const f32);
                if sr.is_finite()
                    && sg.is_finite()
                    && sb.is_finite()
                    && (sr.abs() > 0.01 || sg.abs() > 0.01 || sb.abs() > 0.01)
                    && (sr - orig_r).abs() <= 0.08
                    && (sg - orig_g).abs() <= 0.08
                    && (sb - orig_b).abs() <= 0.08
                {
                    if sec_count < 4 {
                        sec_saved[sec_count] = (off, sr, sg, sb);
                        sec_count += 1;
                    }
                }
            }

            let (diag_cap, diag_txt, tag) = match pass_kind {
                1 => (&CLUB_VOL_DIAG_CAPTURED, &CLUB_VOL_DIAG_TEXT, "vol"),
                2 => (&CLUB_VFX_DIAG_CAPTURED, &CLUB_VFX_DIAG_TEXT, "vfx"),
                3 => (&CLUB_LIGHT_DIAG_CAPTURED, &CLUB_LIGHT_DIAG_TEXT, "render"),
                4 => (&CLUB_LIGHT_DIAG_CAPTURED, &CLUB_LIGHT_DIAG_TEXT, "pack80"),
                5 => (&CLUB_LIGHT_DIAG_CAPTURED, &CLUB_LIGHT_DIAG_TEXT, "pack200"),
                _ => (&CLUB_LIGHT_DIAG_CAPTURED, &CLUB_LIGHT_DIAG_TEXT, "core"),
            };
            let should_log_diag = (pass_kind != 2) || orig_int > 1.0;
            if should_log_diag && !diag_cap.load(Ordering::Acquire) {
                if diag_cap
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
                {
                    let v1d0 = (
                        *(light.add(0x1D0) as *const f32),
                        *(light.add(0x1D4) as *const f32),
                        *(light.add(0x1D8) as *const f32),
                    );
                    let v1e0 = (
                        *(light.add(0x1E0) as *const f32),
                        *(light.add(0x1E4) as *const f32),
                        *(light.add(0x1E8) as *const f32),
                    );
                    let first_sec = if sec_count > 0 { sec_saved[0].0 } else { 0 };
                    if let Ok(mut slot) = diag_txt.try_lock() {
                        *slot = Some(format!(
                            "ViceWaves club_lights[{tag}]: mode={mode} seen={seen} recolored={recolored} vol_hits={vol_hits} vfx_hits={vfx_hits} first_type={ltype} flags=0x{flags:X} flags2=0x{flags2:X} vol_col=0x{orig_vol_col:08X} pos=({x:.1},{y:.1},{z:.1}) orig_rgb=({orig_r:.2},{orig_g:.2},{orig_b:.2}) int={orig_int:.2} sec_cnt={sec_count} sec_off=0x{first_sec:X} v1d0=({:.2},{:.2},{:.2}) v1e0=({:.2},{:.2},{:.2})",
                            v1d0.0, v1d0.1, v1d0.2, v1e0.0, v1e0.1, v1e0.2
                        ));
                    }
                }
            }

            let vol_a = ((orig_vol_col >> 24) & 0xFF) as u8;
            let new_vol_col = pack_color32_abgr(nr, ng, nb, vol_a);
            *(light.add(0x10) as *mut f32) = nr;
            *(light.add(0x14) as *mut f32) = ng;
            *(light.add(0x18) as *mut f32) = nb;
            if scale_intensity {
                *(light.add(0x44) as *mut f32) = new_int;
            }
            *(light.add(0x308) as *mut u32) = new_vol_col;
            for i in 0..sec_count {
                let off = sec_saved[i].0;
                *(light.add(off) as *mut f32) = nr;
                *(light.add(off + 4) as *mut f32) = ng;
                *(light.add(off + 8) as *mut f32) = nb;
            }
            let ret = call_orig();
            *(light.add(0x10) as *mut f32) = orig_r;
            *(light.add(0x14) as *mut f32) = orig_g;
            *(light.add(0x18) as *mut f32) = orig_b;
            if scale_intensity {
                *(light.add(0x44) as *mut f32) = orig_int;
            }
            *(light.add(0x308) as *mut u32) = orig_vol_col;
            for i in 0..sec_count {
                let (off, sr, sg, sb) = sec_saved[i];
                *(light.add(off) as *mut f32) = sr;
                *(light.add(off + 4) as *mut f32) = sg;
                *(light.add(off + 8) as *mut f32) = sb;
            }
            ret
        } else {
            call_orig()
        }
    }

    unsafe extern "C" fn hook_add_scene_light_core(light: *mut u8, sort_dist: f32) -> i32 {
        let orig_ptr = ORIG_ADD_SCENE_LIGHT_CORE_TRAMP.load(Ordering::Acquire);
        if orig_ptr == 0 {
            return -1;
        }
        let orig: AddSceneLightCoreFn = std::mem::transmute(orig_ptr as usize);
        apply_and_call_club_light(light, 0, true, || orig(light, sort_dist))
    }

    unsafe extern "C" fn hook_add_render_light(light: *mut u8, a2: f32, a3: f32, check_flag: u8) {
        let orig_ptr = ORIG_ADD_RENDER_LIGHT_TRAMP.load(Ordering::Acquire);
        if orig_ptr == 0 {
            return;
        }
        let orig: AddRenderLightFn = std::mem::transmute(orig_ptr as usize);
        apply_and_call_club_light(light, 3, true, || orig(light, a2, a3, check_flag));
    }

    unsafe extern "C" fn hook_pack_gpu_light_80(light: *mut u8, out_gpu: *mut u8) {
        let orig_ptr = ORIG_PACK_GPU_LIGHT_80_TRAMP.load(Ordering::Acquire);
        if orig_ptr == 0 {
            return;
        }
        let orig: PackGpuLight80Fn = std::mem::transmute(orig_ptr as usize);
        apply_and_call_club_light(light, 4, false, || orig(light, out_gpu));
    }

    unsafe extern "C" fn hook_pack_gpu_light_200(
        out_gpu: *mut u8,
        light: *mut u8,
        cam_pos: *const u8,
        extra: *const u8,
    ) {
        let orig_ptr = ORIG_PACK_GPU_LIGHT_200_TRAMP.load(Ordering::Acquire);
        if orig_ptr == 0 {
            return;
        }
        let orig: PackGpuLight200Fn = std::mem::transmute(orig_ptr as usize);
        apply_and_call_club_light(light, 5, false, || orig(out_gpu, light, cam_pos, extra));
    }

    #[allow(clippy::too_many_arguments)]
    unsafe extern "C" fn hook_coronas_register(
        pos: *const f32,
        size: f32,
        color32: u32,
        intensity: f32,
        a5: u64,
        a6: u64,
        a7: u64,
        a8: u64,
        a9: u64,
        a10: u64,
        a11: u64,
        a12: u64,
        a13: u64,
        a14: u64,
    ) {
        let orig_ptr = ORIG_CORONAS_REGISTER_TRAMP.load(Ordering::Acquire);
        if orig_ptr == 0 {
            return;
        }
        let mode = club_effective_mode();
        let mut final_col = color32;
        if !pos.is_null() {
            let x = *pos;
            let y = *pos.add(1);
            let z = *pos.add(2);
            if in_nine1nine_bounds(x, y, z) {
                if CLUB_MAP_ACTIVE.load(Ordering::Relaxed) {
                    let corona_ltype = if y >= 486.0 && z >= 4.8 { 2 } else { 1 };
                    let zone_str = classify_nine1nine_zone(x, y, z, corona_ltype).as_str();
                    record_club_map_entry(MappedClubLight {
                        zone: zone_str,
                        ltype: corona_ltype,
                        is_corona: true,
                        x,
                        y,
                        z,
                        flags: 0,
                        flags2: 0,
                        vol_col: color32,
                        orig_rgb: [
                            (color32 & 0xFF) as f32 / 255.0,
                            ((color32 >> 8) & 0xFF) as f32 / 255.0,
                            ((color32 >> 16) & 0xFF) as f32 / 255.0,
                        ],
                        orig_int: intensity,
                        dedup_key: (
                            (x * 4.0).round() as i32,
                            (y * 4.0).round() as i32,
                            (z * 4.0).round() as i32,
                            corona_ltype,
                            true,
                            zone_str,
                        ),
                    });
                }
                if mode != 0 {
                    let hour = CLUB_GAME_HOUR.load(Ordering::Relaxed);
                    let (_bass, _beat, _avg, prev_look, cur_look, look_blend, elapsed_s) =
                        current_club_beat_state();
                    if let Some(new_col) = compute_club_corona_color32(
                        mode,
                        hour,
                        prev_look,
                        cur_look,
                        look_blend,
                        x,
                        y,
                        z,
                        color32,
                        elapsed_s,
                    ) {
                        final_col = new_col;
                    }
                }
            }
        }
        let orig: CoronasRegisterFn = std::mem::transmute(orig_ptr as usize);
        orig(
            pos, size, final_col, intensity, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14,
        );
    }

    unsafe extern "C" fn hook_add_vol_light(light: *mut u8, key: u64) {
        let base = IMAGE_BASE.load(Ordering::Acquire) as usize;
        if base == 0 {
            return;
        }
        let orig: AddVolLightFn = std::mem::transmute(base + RVA_ADD_VOL_LIGHT_IMPL);
        apply_and_call_club_light(light, 1, true, || orig(light, key));
    }

    unsafe extern "C" fn hook_light_vfx(rcx: usize, rdx: usize, light: *mut u8, r9: usize) {
        let base = IMAGE_BASE.load(Ordering::Acquire) as usize;
        if base == 0 {
            return;
        }
        let orig: LightVfxFn = std::mem::transmute(base + RVA_LIGHT_VFX_IMPL);
        apply_and_call_club_light(light, 2, true, || orig(rcx, rdx, light, r9));
    }

    unsafe fn patch_16_bytes(target_addr: usize, hook_addr: usize, tramp_slot: *mut u8) -> bool {
        std::ptr::copy_nonoverlapping(target_addr as *const u8, tramp_slot, 16);
        write_abs_jmp(tramp_slot.add(16), target_addr + 16);

        let mut old_prot: u32 = 0;
        if VirtualProtect(
            target_addr as *mut c_void,
            16,
            PAGE_EXECUTE_READWRITE,
            &mut old_prot,
        ) == 0
        {
            return false;
        }
        write_abs_jmp(target_addr as *mut u8, hook_addr);
        *(target_addr as *mut u8).add(14) = 0x90;
        *(target_addr as *mut u8).add(15) = 0x90;
        let mut dummy: u32 = 0;
        let _ = VirtualProtect(target_addr as *mut c_void, 16, old_prot, &mut dummy);
        let _ = FlushInstructionCache(GetCurrentProcess(), target_addr as *const c_void, 16);
        true
    }

    unsafe fn restore_16_bytes(target_addr: usize, orig: &[u8; 16]) {
        if target_addr == 0 {
            return;
        }
        let mut old_prot: u32 = 0;
        if VirtualProtect(
            target_addr as *mut c_void,
            16,
            PAGE_EXECUTE_READWRITE,
            &mut old_prot,
        ) != 0
        {
            std::ptr::copy_nonoverlapping(orig.as_ptr(), target_addr as *mut u8, 16);
            let mut dummy: u32 = 0;
            let _ = VirtualProtect(target_addr as *mut c_void, 16, old_prot, &mut dummy);
            let _ = FlushInstructionCache(GetCurrentProcess(), target_addr as *const c_void, 16);
        }
    }

    unsafe fn patch_15_bytes(target_addr: usize, hook_addr: usize, tramp_slot: *mut u8) -> bool {
        std::ptr::copy_nonoverlapping(target_addr as *const u8, tramp_slot, 15);
        write_abs_jmp(tramp_slot.add(15), target_addr + 15);

        let mut old_prot: u32 = 0;
        if VirtualProtect(
            target_addr as *mut c_void,
            15,
            PAGE_EXECUTE_READWRITE,
            &mut old_prot,
        ) == 0
        {
            return false;
        }
        write_abs_jmp(target_addr as *mut u8, hook_addr);
        *(target_addr as *mut u8).add(14) = 0x90;
        let mut dummy: u32 = 0;
        let _ = VirtualProtect(target_addr as *mut c_void, 15, old_prot, &mut dummy);
        let _ = FlushInstructionCache(GetCurrentProcess(), target_addr as *const c_void, 15);
        true
    }

    unsafe fn restore_15_bytes(target_addr: usize, orig: &[u8; 15]) {
        if target_addr == 0 {
            return;
        }
        let mut old_prot: u32 = 0;
        if VirtualProtect(
            target_addr as *mut c_void,
            15,
            PAGE_EXECUTE_READWRITE,
            &mut old_prot,
        ) != 0
        {
            std::ptr::copy_nonoverlapping(orig.as_ptr(), target_addr as *mut u8, 15);
            let mut dummy: u32 = 0;
            let _ = VirtualProtect(target_addr as *mut c_void, 15, old_prot, &mut dummy);
            let _ = FlushInstructionCache(GetCurrentProcess(), target_addr as *const c_void, 15);
        }
    }

    unsafe fn patch_19_bytes(target_addr: usize, hook_addr: usize, tramp_slot: *mut u8) -> bool {
        std::ptr::copy_nonoverlapping(target_addr as *const u8, tramp_slot, 19);
        write_abs_jmp(tramp_slot.add(19), target_addr + 19);

        let mut old_prot: u32 = 0;
        if VirtualProtect(
            target_addr as *mut c_void,
            19,
            PAGE_EXECUTE_READWRITE,
            &mut old_prot,
        ) == 0
        {
            return false;
        }
        write_abs_jmp(target_addr as *mut u8, hook_addr);
        for off in 14..19 {
            *(target_addr as *mut u8).add(off) = 0x90;
        }
        let mut dummy: u32 = 0;
        let _ = VirtualProtect(target_addr as *mut c_void, 19, old_prot, &mut dummy);
        let _ = FlushInstructionCache(GetCurrentProcess(), target_addr as *const c_void, 19);
        true
    }

    unsafe fn restore_19_bytes(target_addr: usize, orig: &[u8; 19]) {
        if target_addr == 0 {
            return;
        }
        let mut old_prot: u32 = 0;
        if VirtualProtect(
            target_addr as *mut c_void,
            19,
            PAGE_EXECUTE_READWRITE,
            &mut old_prot,
        ) != 0
        {
            std::ptr::copy_nonoverlapping(orig.as_ptr(), target_addr as *mut u8, 19);
            let mut dummy: u32 = 0;
            let _ = VirtualProtect(target_addr as *mut c_void, 19, old_prot, &mut dummy);
            let _ = FlushInstructionCache(GetCurrentProcess(), target_addr as *const c_void, 19);
        }
    }

    extern "C" fn hook_heat_haze_render(rcx: usize, rdx: usize, r8: usize) -> usize {
        if NO_HEAT_HAZE_ENABLED.load(Ordering::Relaxed) {
            let base = IMAGE_BASE.load(Ordering::Acquire) as usize;
            if base != 0 {
                unsafe {
                    let holder = *((base + RVA_HEAT_HAZE_SKIP_RT_PTR) as *const usize);
                    if holder != 0 {
                        let rt = *((holder + 0x28) as *const usize);
                        if rt != 0 {
                            return rt;
                        }
                    }
                }
            }
        }
        let base = IMAGE_BASE.load(Ordering::Acquire) as usize;
        if base == 0 {
            return 0;
        }
        let orig: extern "C" fn(usize, usize, usize) -> usize =
            unsafe { std::mem::transmute(base + RVA_HEAT_HAZE_RENDER_FN) };
        orig(rcx, rdx, r8)
    }

    unsafe extern "C" fn hook_ui_pic_resolve(
        a1: usize,
        a2: usize,
        mut asset_key: u64,
        a4: usize,
    ) -> usize {
        let mapped = lookup_wheel_pic_override(asset_key);
        if mapped != 0 {
            asset_key = mapped;
        }
        let orig: unsafe extern "C" fn(usize, usize, u64, usize) -> usize =
            std::mem::transmute(UI_PIC_RESOLVE_ORIG.load(Ordering::Acquire) as usize);
        orig(a1, a2, asset_key, a4)
    }

    unsafe extern "C" fn hook_ui_pic_gate1(obj: *const u64) -> u8 {
        if WHEEL_PIC_COUNT.load(Ordering::Acquire) > 0 && (obj as usize) >= 0x1_0000 {
            let key = *obj.add(1);
            if lookup_wheel_pic_override(key) != 0 {
                return 1;
            }
        }
        let orig: unsafe extern "C" fn(*const u64) -> u8 =
            std::mem::transmute(UI_PIC_GATE1_ORIG.load(Ordering::Acquire) as usize);
        orig(obj)
    }

    unsafe extern "C" fn hook_ui_pic_gate2(out_wh: *mut f32, mut asset_key: u64) {
        let mapped = lookup_wheel_pic_override(asset_key);
        if mapped != 0 {
            asset_key = mapped;
        }
        let orig: unsafe extern "C" fn(*mut f32, u64) =
            std::mem::transmute(UI_PIC_GATE2_ORIG.load(Ordering::Acquire) as usize);
        orig(out_wh, asset_key)
    }

    pub(super) unsafe fn resolve_vise_jmp_ptr_slot(
        func_addr: usize,
        prologue_off: usize,
    ) -> Option<usize> {
        let sites = if prologue_off != 0 {
            [Some(func_addr.wrapping_add(prologue_off)), Some(func_addr)]
        } else {
            [Some(func_addr), None]
        };
        for site in sites.into_iter().flatten() {
            if site < 0x1_0000 {
                continue;
            }
            let b = std::slice::from_raw_parts(site as *const u8, 6);
            if b[0] == 0xE9 {
                let disp = i32::from_le_bytes([b[1], b[2], b[3], b[4]]) as isize;
                let Some(relay_i) = (site as isize).checked_add(5).and_then(|v| v.checked_add(disp))
                else {
                    continue;
                };
                let relay = relay_i as usize;
                if relay < 0x1_0000 {
                    continue;
                }
                let rb = std::slice::from_raw_parts(relay as *const u8, 0x3A);
                if rb[0] == 0xFF && rb[1] == 0x25 {
                    let pdisp = i32::from_le_bytes([rb[2], rb[3], rb[4], rb[5]]) as isize;
                    let Some(slot1_i) =
                        (relay as isize).checked_add(6).and_then(|v| v.checked_add(pdisp))
                    else {
                        continue;
                    };
                    let slot1 = slot1_i as usize;
                    if slot1 < 0x1_0000 {
                        continue;
                    }
                    if pdisp != 0 {
                        let hop2 = *(slot1 as *const usize);
                        if hop2 >= 0x1_0000 {
                            let hb = std::slice::from_raw_parts(hop2 as *const u8, 6);
                            if hb[0] == 0xFF && hb[1] == 0x25 {
                                let pdisp2 =
                                    i32::from_le_bytes([hb[2], hb[3], hb[4], hb[5]]) as isize;
                                if let Some(slot2_i) =
                                    (hop2 as isize).checked_add(6).and_then(|v| v.checked_add(pdisp2))
                                {
                                    let slot2 = slot2_i as usize;
                                    if slot2 >= 0x1_0000 {
                                        return Some(slot2);
                                    }
                                }
                            }
                        }
                    }
                    return Some(slot1);
                }
                for i in 0..=0x34 {
                    if rb[i..i + 6] == [0xFF, 0x25, 0x00, 0x00, 0x00, 0x00] {
                        return Some(relay + i + 6);
                    }
                }
            } else if b[0] == 0xFF && b[1] == 0x25 {
                let pdisp = i32::from_le_bytes([b[2], b[3], b[4], b[5]]) as isize;
                if let Some(slot_i) =
                    (site as isize).checked_add(6).and_then(|v| v.checked_add(pdisp))
                {
                    let slot = slot_i as usize;
                    if slot >= 0x1_0000 {
                        return Some(slot);
                    }
                }
            }
        }
        None
    }

    unsafe fn chain_vise_ptr_hook(
        func_addr: usize,
        prologue_off: usize,
        hook_addr: usize,
        slot_store: &AtomicU64,
        orig_store: &AtomicU64,
    ) -> bool {
        let Some(slot) = resolve_vise_jmp_ptr_slot(func_addr, prologue_off) else {
            return false;
        };
        let orig = *(slot as *const u64);
        if orig < 0x1_0000 || orig == hook_addr as u64 {
            return false;
        }
        orig_store.store(orig, Ordering::Release);
        let mut old_prot: u32 = 0;
        if VirtualProtect(slot as *mut c_void, 8, PAGE_EXECUTE_READWRITE, &mut old_prot) != 0 {
            *(slot as *mut u64) = hook_addr as u64;
            let mut dummy: u32 = 0;
            let _ = VirtualProtect(slot as *mut c_void, 8, old_prot, &mut dummy);
            let _ = FlushInstructionCache(GetCurrentProcess(), slot as *const c_void, 8);
            slot_store.store(slot as u64, Ordering::Release);
            true
        } else {
            orig_store.store(0, Ordering::Release);
            false
        }
    }

    unsafe fn unchain_vise_ptr_hook(slot_store: &AtomicU64, orig_store: &AtomicU64) {
        let slot = slot_store.swap(0, Ordering::AcqRel) as usize;
        let orig = orig_store.swap(0, Ordering::AcqRel);
        if slot != 0 && orig != 0 {
            let mut old_prot: u32 = 0;
            if VirtualProtect(slot as *mut c_void, 8, PAGE_EXECUTE_READWRITE, &mut old_prot) != 0 {
                *(slot as *mut u64) = orig;
                let mut dummy: u32 = 0;
                let _ = VirtualProtect(slot as *mut c_void, 8, old_prot, &mut dummy);
                let _ = FlushInstructionCache(GetCurrentProcess(), slot as *const c_void, 8);
            }
        }
    }

    pub fn install(base_address: u64, image_size: u64, coff_timestamp: u32) -> Result<String, String> {
        if INSTALLED.load(Ordering::Acquire) {
            return Ok("ja ativo".into());
        }
        if coff_timestamp != EXPECTED_COFF_TIMESTAMP {
            return Err(format!(
                "timestamp 0x{coff_timestamp:08X} != 0x{EXPECTED_COFF_TIMESTAMP:08X}"
            ));
        }
        if base_address == 0 || image_size < 0x0500_0000 {
            return Err("base_address/image_size invalido".into());
        }

        let base = base_address as usize;
        if (image_size as usize) > RVA_RADIO_WHEEL_OPEN {
            WHEEL_OPEN_ADDR.store(base + RVA_RADIO_WHEEL_OPEN, Ordering::Release);
        }
        let get_st_addr = base + RVA_GET_ENTITY_RADIO_STATION;
        let genre_addr = base + RVA_GET_ENTITY_RADIO_GENRE;
        let song_addr = base + RVA_FIND_SONG_TEXT;
        let artist_addr = base + RVA_FIND_ARTIST_TEXT;
        let vol_addr = base + RVA_GET_RADIO_VOLUME_DB;
        let set_voice_vol_addr = base + RVA_SET_VOICE_VOLUME_DB;
        let get_genre_info_addr = base + RVA_GET_STATION_GENRE_INFO;
        let is_music_addr = base + RVA_IS_STATION_PLAYING_MUSIC;
        let emitter_update_addr = base + RVA_EMITTER_UPDATE_AUDIO;
        let find_loudest_station_addr = base + RVA_FIND_LOUDEST_STATION;
        let get_station_by_hash_addr = base + RVA_GET_STATION_BY_HASH;
        let is_music_core_impl_addr = base + RVA_IS_MUSIC_CORE_IMPL;
        let get_current_music_track_addr = base + RVA_GET_CURRENT_MUSIC_TRACK;
        let get_entity_station_ptr_addr = base + RVA_GET_ENTITY_STATION_PTR;
        let is_station_danceable_impl_addr = base + RVA_IS_STATION_DANCEABLE_IMPL;
        let is_track_dance_win_addr = base + RVA_IS_TRACK_DANCE_WIN;

        let mut vol_patched = false;
        let mut emitter_update_patched = false;
        let mut emitter_voice_patched: usize = 0;
        let mut genre_patched: usize = 0;
        let mut club_lights_patched: usize = 0;
        let mut club_video_patched: usize = 0;
        let mut heat_haze_patched: usize = 0;
        let mut pic_binds_patched: usize = 0;
        let mut voice_patched: usize = 0;

        unsafe {
            let st_bytes = std::slice::from_raw_parts(get_st_addr as *const u8, 9);
            if st_bytes != EXPECTED_GET_STATION_PROLOGUE {
                return Err("assinatura de GetEntityRadioStation divergiu".into());
            }
            let song_bytes = std::slice::from_raw_parts(song_addr as *const u8, 17);
            if song_bytes != EXPECTED_QUERY_PROLOGUE {
                return Err("assinatura de FindEntityRadioSongText divergiu".into());
            }
            let artist_bytes = std::slice::from_raw_parts(artist_addr as *const u8, 17);
            if artist_bytes != EXPECTED_QUERY_PROLOGUE {
                return Err("assinatura de FindEntityRadioArtistText divergiu".into());
            }
            let genre_ok = std::slice::from_raw_parts(genre_addr as *const u8, 17)
                == EXPECTED_QUERY_PROLOGUE;
            let vol_ok = std::slice::from_raw_parts(vol_addr as *const u8, 14)
                == EXPECTED_RADIO_VOL_PROLOGUE;
            let emitter_update_ok = std::slice::from_raw_parts(emitter_update_addr as *const u8, 15)
                == EXPECTED_EMITTER_UPDATE_PROLOGUE;

            // Center near `base + 0x0280_0000` so all sites (0x0042B9D0..0x0526A1BC) are within rel32.
            let page = alloc_near_rwx(base + 0x0280_0000);
            if page.is_null() {
                return Err("VirtualAlloc falhou".into());
            }

            let tramp_song = page as *mut u8;
            let tramp_artist = tramp_song.add(64);
            let tramp_genre = tramp_song.add(128);
            let tramp_vol = tramp_song.add(192);
            let stub_station_genre = tramp_song.add(384);
            let stub_station_music = tramp_song.add(416);
            let tramp_emitter_update = tramp_song.add(1088);
            let stub_emitter_voice = tramp_song.add(1152);
            let stub_dance_find_st = tramp_song.add(1184);
            let stub_dance_get_st = tramp_song.add(1216);
            let stub_is_music_core = tramp_song.add(1248);
            let stub_get_track = tramp_song.add(1536);
            let stub_is_danceable = tramp_song.add(1568);
            let stub_cond_ent_station = tramp_song.add(1600);
            let tramp_cond_danceable_track = tramp_song.add(1664);
            let tramp_cond_track_time = tramp_song.add(1728);
            let tramp_emitter_vol = tramp_song.add(1792);
            let stub_query_closest_st = tramp_song.add(1856);
            let tramp_ped_dance_reason = tramp_song.add(1920);
            let tramp_cond_beat_track = tramp_song.add(1984);
            let stub_emitter_voice_final = tramp_song.add(2048);

            IMAGE_BASE.store(base_address, Ordering::Release);
            CACHED_MUSIC_GENRE_INFO.store(0, Ordering::Release);
            CACHED_DANCE_STATION_PTR.store(0, Ordering::Release);
            CACHED_ANY_MUSIC_STATION_PTR.store(0, Ordering::Release);
            GET_CLOSEST_STATION_FN.store((base + RVA_GET_CLOSEST_STATION) as u64, Ordering::Release);
            GET_STATION_FN.store(get_st_addr as u64, Ordering::Release);
            GET_GENRE_INFO_FN.store(get_genre_info_addr as u64, Ordering::Release);
            IS_PLAYING_MUSIC_FN.store(is_music_addr as u64, Ordering::Release);
            SET_VOICE_VOL_FN.store(set_voice_vol_addr as u64, Ordering::Release);
            FIND_LOUDEST_STATION_FN.store(find_loudest_station_addr as u64, Ordering::Release);
            GET_STATION_BY_HASH_FN.store(get_station_by_hash_addr as u64, Ordering::Release);
            IS_MUSIC_CORE_IMPL_FN.store(is_music_core_impl_addr as u64, Ordering::Release);
            GET_CURRENT_MUSIC_TRACK_FN.store(get_current_music_track_addr as u64, Ordering::Release);
            GET_ENTITY_STATION_PTR_FN.store(get_entity_station_ptr_addr as u64, Ordering::Release);
            IS_STATION_DANCEABLE_FN.store(is_station_danceable_impl_addr as u64, Ordering::Release);
            IS_TRACK_DANCE_WIN_FN.store(is_track_dance_win_addr as u64, Ordering::Release);
            ORIG_SONG_TRAMP.store(tramp_song as u64, Ordering::Release);
            ORIG_ARTIST_TRAMP.store(tramp_artist as u64, Ordering::Release);
            TRAMP_PAGE.store(page as u64, Ordering::Release);

            if !patch_17_bytes(song_addr, hook_find_song as *const () as usize, tramp_song) {
                let _ = VirtualFree(page, 0, MEM_RELEASE);
                TRAMP_PAGE.store(0, Ordering::Release);
                return Err("falha ao aplicar patch em FindEntityRadioSongText".into());
            }
            SONG_TARGET_ADDR.store(song_addr as u64, Ordering::Release);

            if !patch_17_bytes(artist_addr, hook_find_artist as *const () as usize, tramp_artist) {
                restore_17_bytes(song_addr);
                SONG_TARGET_ADDR.store(0, Ordering::Release);
                let _ = VirtualFree(page, 0, MEM_RELEASE);
                TRAMP_PAGE.store(0, Ordering::Release);
                return Err("falha ao aplicar patch em FindEntityRadioArtistText".into());
            }
            ARTIST_TARGET_ADDR.store(artist_addr as u64, Ordering::Release);

            if genre_ok {
                ORIG_GENRE_TRAMP.store(tramp_genre as u64, Ordering::Release);
                if patch_17_bytes(genre_addr, hook_find_genre as *const () as usize, tramp_genre) {
                    GENRE_TARGET_ADDR.store(genre_addr as u64, Ordering::Release);
                    genre_patched += 1;
                }
            }

            write_abs_jmp(
                stub_station_genre,
                hook_station_genre_info as *const () as usize,
            );
            for (idx, (rva, expected, is_jmp)) in GENRE_INFO_CALL_SITES.iter().enumerate() {
                let site_addr = base + *rva;
                let cur = std::slice::from_raw_parts(site_addr as *const u8, 5);
                if cur == expected
                    && patch_rel32_branch(site_addr, stub_station_genre as usize, *is_jmp)
                {
                    GENRE_SITE_ADDRS[idx].store(site_addr as u64, Ordering::Release);
                    genre_patched += 1;
                }
            }

            write_abs_jmp(
                stub_station_music,
                hook_station_is_music as *const () as usize,
            );
            for (idx, (rva, expected, is_jmp)) in IS_MUSIC_CALL_SITES.iter().enumerate() {
                let site_addr = base + *rva;
                let cur = std::slice::from_raw_parts(site_addr as *const u8, 5);
                if cur == expected
                    && patch_rel32_branch(site_addr, stub_station_music as usize, *is_jmp)
                {
                    MUSIC_SITE_ADDRS[idx].store(site_addr as u64, Ordering::Release);
                    genre_patched += 1;
                }
            }

            if vol_ok {
                ORIG_VOL_TRAMP.store(tramp_vol as u64, Ordering::Release);
                if patch_vol_14_bytes(vol_addr, hook_radio_volume_db as *const () as usize, tramp_vol) {
                    VOL_TARGET_ADDR.store(vol_addr as u64, Ordering::Release);
                    vol_patched = true;
                }
            }

            for (idx, (rva, expected, is_jmp)) in RADIO_VOICE_SITES.iter().enumerate() {
                // Per-site stub: `mov r8d, idx` (41 B8 imm32) + `jmp [rip+0] <hook>` (14 bytes)
                let stub = tramp_song.add(512 + idx * 32);
                *stub.add(0) = 0x41;
                *stub.add(1) = 0xB8;
                std::ptr::copy_nonoverlapping((idx as u32).to_le_bytes().as_ptr(), stub.add(2), 4);
                write_abs_jmp(stub.add(6), hook_radio_emitter_voice_vol as *const () as usize);

                let site_addr = base + *rva;
                let cur = std::slice::from_raw_parts(site_addr as *const u8, 5);
                if cur == expected && patch_rel32_branch(site_addr, stub as usize, *is_jmp) {
                    VOICE_SITE_ADDRS[idx].store(site_addr as u64, Ordering::Release);
                    voice_patched += 1;
                }
            }

            if emitter_update_ok {
                ORIG_EMITTER_UPDATE_TRAMP.store(tramp_emitter_update as u64, Ordering::Release);
                if patch_15_bytes(
                    emitter_update_addr,
                    hook_emitter_update_audio as *const () as usize,
                    tramp_emitter_update,
                ) {
                    EMITTER_UPDATE_TARGET_ADDR.store(emitter_update_addr as u64, Ordering::Release);
                    emitter_update_patched = true;
                }
            }

            if emitter_update_patched {
                write_abs_jmp(
                    stub_emitter_voice,
                    hook_per_emitter_voice_vol as *const () as usize,
                );
                write_abs_jmp(
                    stub_emitter_voice_final,
                    hook_per_emitter_final_voice_vol as *const () as usize,
                );
                for (idx, (rva, expected, is_jmp, is_final_boost)) in
                    EMITTER_VOICE_SITES.iter().enumerate()
                {
                    let site_addr = base + *rva;
                    let cur = std::slice::from_raw_parts(site_addr as *const u8, 5);
                    let stub_addr = if *is_final_boost {
                        stub_emitter_voice_final as usize
                    } else {
                        stub_emitter_voice as usize
                    };
                    if cur == expected && patch_rel32_branch(site_addr, stub_addr, *is_jmp) {
                        EMITTER_VOICE_SITE_ADDRS[idx].store(site_addr as u64, Ordering::Release);
                        emitter_voice_patched += 1;
                    }
                }
            }

            let find_em_hooks: [usize; 3] = [
                hook_find_emitter_0 as *const () as usize,
                hook_find_emitter_1 as *const () as usize,
                hook_find_emitter_2 as *const () as usize,
            ];
            for (idx, (rva, expected)) in FIND_EMITTER_PROLOGUES.iter().enumerate() {
                let target_addr = base + *rva;
                let cur = std::slice::from_raw_parts(target_addr as *const u8, 19);
                let tramp = tramp_song.add(1280 + idx * 64);
                if cur == expected {
                    ORIG_FIND_EM_TRAMPS[idx].store(tramp as u64, Ordering::Release);
                    if patch_19_bytes(target_addr, find_em_hooks[idx], tramp) {
                        FIND_EM_TARGET_ADDRS[idx].store(target_addr as u64, Ordering::Release);
                        genre_patched += 1;
                    }
                }
            }

            write_abs_jmp(
                stub_dance_find_st,
                hook_dance_find_station as *const () as usize,
            );
            {
                let site_addr = base + RVA_DANCE_FIND_STATION_CALL;
                let cur = std::slice::from_raw_parts(site_addr as *const u8, 5);
                if cur == EXPECTED_DANCE_FIND_STATION_CALL
                    && patch_rel32_branch(site_addr, stub_dance_find_st as usize, false)
                {
                    DANCE_FIND_ST_SITE_ADDR.store(site_addr as u64, Ordering::Release);
                    genre_patched += 1;
                }
            }

            write_abs_jmp(
                stub_dance_get_st,
                hook_dance_get_station as *const () as usize,
            );
            for (idx, (rva, expected, is_jmp)) in DANCE_GET_STATION_SITES.iter().enumerate() {
                let site_addr = base + *rva;
                let cur = std::slice::from_raw_parts(site_addr as *const u8, 5);
                if cur == expected
                    && patch_rel32_branch(site_addr, stub_dance_get_st as usize, *is_jmp)
                {
                    DANCE_GET_ST_SITE_ADDRS[idx].store(site_addr as u64, Ordering::Release);
                    genre_patched += 1;
                }
            }

            write_abs_jmp(
                stub_is_music_core,
                hook_is_music_core as *const () as usize,
            );
            {
                let site_addr = base + RVA_IS_MUSIC_CORE_JMP;
                let cur = std::slice::from_raw_parts(site_addr as *const u8, 5);
                if cur == EXPECTED_IS_MUSIC_CORE_JMP
                    && patch_rel32_branch(site_addr, stub_is_music_core as usize, true)
                {
                    IS_MUSIC_CORE_JMP_ADDR.store(site_addr as u64, Ordering::Release);
                    genre_patched += 1;
                }
            }

            write_abs_jmp(
                stub_get_track,
                hook_get_current_music_track as *const () as usize,
            );
            {
                let site_addr = base + RVA_GET_TRACK_JMP;
                let cur = std::slice::from_raw_parts(site_addr as *const u8, 5);
                if cur == EXPECTED_GET_TRACK_JMP
                    && patch_rel32_branch(site_addr, stub_get_track as usize, true)
                {
                    GET_TRACK_JMP_ADDR.store(site_addr as u64, Ordering::Release);
                    genre_patched += 1;
                }
            }

            write_abs_jmp(
                stub_is_danceable,
                hook_is_station_danceable as *const () as usize,
            );
            {
                let site_addr = base + RVA_IS_DANCEABLE_CALL;
                let cur = std::slice::from_raw_parts(site_addr as *const u8, 5);
                if cur == EXPECTED_IS_DANCEABLE_CALL
                    && patch_rel32_branch(site_addr, stub_is_danceable as usize, false)
                {
                    IS_DANCEABLE_CALL_ADDR.store(site_addr as u64, Ordering::Release);
                    genre_patched += 1;
                }
            }

            write_abs_jmp(
                stub_cond_ent_station,
                hook_cond_ent_station as *const () as usize,
            );
            {
                let site_addr = base + RVA_COND_ENT_STATION_CALL;
                let cur = std::slice::from_raw_parts(site_addr as *const u8, 5);
                if cur == EXPECTED_COND_ENT_STATION_CALL
                    && patch_rel32_branch(site_addr, stub_cond_ent_station as usize, false)
                {
                    COND_ENT_STATION_CALL_ADDR.store(site_addr as u64, Ordering::Release);
                    genre_patched += 1;
                }
            }

            {
                let target_addr = base + RVA_COND_DANCEABLE_TRACK;
                let cur = std::slice::from_raw_parts(target_addr as *const u8, 16);
                if cur == EXPECTED_COND_DANCEABLE_TRACK_PROLOGUE {
                    ORIG_COND_DANCEABLE_TRAMP.store(tramp_cond_danceable_track as u64, Ordering::Release);
                    if patch_16_bytes(
                        target_addr,
                        hook_cond_danceable_track as *const () as usize,
                        tramp_cond_danceable_track,
                    ) {
                        COND_DANCEABLE_TARGET_ADDR.store(target_addr as u64, Ordering::Release);
                        genre_patched += 1;
                    }
                }
            }

            {
                let target_addr = base + RVA_COND_TRACK_TIME;
                let cur = std::slice::from_raw_parts(target_addr as *const u8, 16);
                if cur == EXPECTED_COND_TRACK_TIME_PROLOGUE {
                    ORIG_COND_TRACK_TIME_TRAMP.store(tramp_cond_track_time as u64, Ordering::Release);
                    if patch_16_bytes(
                        target_addr,
                        hook_cond_track_time as *const () as usize,
                        tramp_cond_track_time,
                    ) {
                        COND_TRACK_TIME_TARGET_ADDR.store(target_addr as u64, Ordering::Release);
                        genre_patched += 1;
                    }
                }
            }

            {
                let target_addr = base + RVA_EMITTER_EFFECTIVE_VOL;
                let cur = std::slice::from_raw_parts(target_addr as *const u8, 15);
                if cur == EXPECTED_EMITTER_VOL_PROLOGUE {
                    ORIG_EMITTER_VOL_TRAMP.store(tramp_emitter_vol as u64, Ordering::Release);
                    if patch_15_bytes(
                        target_addr,
                        hook_emitter_effective_vol as *const () as usize,
                        tramp_emitter_vol,
                    ) {
                        EMITTER_VOL_TARGET_ADDR.store(target_addr as u64, Ordering::Release);
                        genre_patched += 1;
                    }
                }
            }

            write_abs_jmp(
                stub_query_closest_st,
                hook_query_closest_station as *const () as usize,
            );
            {
                let site_addr = base + RVA_QUERY_CLOSEST_ST_CALL;
                let cur = std::slice::from_raw_parts(site_addr as *const u8, 5);
                if cur == EXPECTED_QUERY_CLOSEST_ST_CALL
                    && patch_rel32_branch(site_addr, stub_query_closest_st as usize, false)
                {
                    QUERY_CLOSEST_ST_CALL_ADDR.store(site_addr as u64, Ordering::Release);
                    genre_patched += 1;
                }
            }

            {
                let target_addr = base + RVA_PED_DANCE_REASON;
                let cur = std::slice::from_raw_parts(target_addr as *const u8, 15);
                if cur == EXPECTED_PED_DANCE_REASON_PROLOGUE {
                    ORIG_PED_DANCE_REASON_TRAMP.store(tramp_ped_dance_reason as u64, Ordering::Release);
                    if patch_15_bytes(
                        target_addr,
                        hook_ped_dance_music_reason as *const () as usize,
                        tramp_ped_dance_reason,
                    ) {
                        PED_DANCE_REASON_TARGET_ADDR.store(target_addr as u64, Ordering::Release);
                        genre_patched += 1;
                    }
                }
            }

            {
                let target_addr = base + RVA_COND_BEAT_TRACK;
                let cur = std::slice::from_raw_parts(target_addr as *const u8, 15);
                if cur == EXPECTED_COND_BEAT_TRACK_PROLOGUE {
                    ORIG_COND_BEAT_TRAMP.store(tramp_cond_beat_track as u64, Ordering::Release);
                    if patch_15_bytes(
                        target_addr,
                        hook_cond_beat_track as *const () as usize,
                        tramp_cond_beat_track,
                    ) {
                        COND_BEAT_TARGET_ADDR.store(target_addr as u64, Ordering::Release);
                        genre_patched += 1;
                    }
                }
            }

            {
                let target_addr = base + RVA_ADD_SCENE_LIGHT_CORE;
                let tramp_add_scene_light_core = tramp_song.add(2112);
                let cur = std::slice::from_raw_parts(target_addr as *const u8, 17);
                if cur == EXPECTED_ADD_SCENE_LIGHT_CORE_PROLOGUE {
                    ORIG_ADD_SCENE_LIGHT_CORE_TRAMP
                        .store(tramp_add_scene_light_core as u64, Ordering::Release);
                    if patch_17_bytes(
                        target_addr,
                        hook_add_scene_light_core as *const () as usize,
                        tramp_add_scene_light_core,
                    ) {
                        ADD_SCENE_LIGHT_CORE_TARGET_ADDR
                            .store(target_addr as u64, Ordering::Release);
                        club_lights_patched += 1;
                    }
                }
            }
            {
                let stub_add_vol_light = tramp_song.add(2176);
                write_abs_jmp(stub_add_vol_light, hook_add_vol_light as *const () as usize);
                let site_addr = base + RVA_ADD_VOL_LIGHT_CALL;
                let cur = std::slice::from_raw_parts(site_addr as *const u8, 5);
                if cur == EXPECTED_ADD_VOL_LIGHT_CALL
                    && patch_rel32_branch(site_addr, stub_add_vol_light as usize, false)
                {
                    ADD_VOL_LIGHT_CALL_ADDR.store(site_addr as u64, Ordering::Release);
                    club_lights_patched += 1;
                }
            }
            {
                let stub_light_vfx = tramp_song.add(2208);
                write_abs_jmp(stub_light_vfx, hook_light_vfx as *const () as usize);
                let site_addr = base + RVA_LIGHT_VFX_CALL;
                let cur = std::slice::from_raw_parts(site_addr as *const u8, 5);
                if cur == EXPECTED_LIGHT_VFX_CALL
                    && patch_rel32_branch(site_addr, stub_light_vfx as usize, false)
                {
                    LIGHT_VFX_CALL_ADDR.store(site_addr as u64, Ordering::Release);
                    club_lights_patched += 1;
                }
            }
            {
                let target_addr = base + RVA_ADD_RENDER_LIGHT;
                let tramp_add_render_light = tramp_song.add(2240);
                let cur = std::slice::from_raw_parts(target_addr as *const u8, 15);
                if cur == EXPECTED_ADD_RENDER_LIGHT_PROLOGUE {
                    ORIG_ADD_RENDER_LIGHT_TRAMP
                        .store(tramp_add_render_light as u64, Ordering::Release);
                    if patch_15_bytes(
                        target_addr,
                        hook_add_render_light as *const () as usize,
                        tramp_add_render_light,
                    ) {
                        ADD_RENDER_LIGHT_TARGET_ADDR.store(target_addr as u64, Ordering::Release);
                        club_lights_patched += 1;
                    }
                }
            }
            {
                let target_addr = base + RVA_PACK_GPU_LIGHT_80;
                let tramp_pack_gpu_light_80 = tramp_song.add(2304);
                let cur = std::slice::from_raw_parts(target_addr as *const u8, 16);
                if cur == EXPECTED_PACK_GPU_LIGHT_80_PROLOGUE {
                    ORIG_PACK_GPU_LIGHT_80_TRAMP
                        .store(tramp_pack_gpu_light_80 as u64, Ordering::Release);
                    if patch_16_bytes(
                        target_addr,
                        hook_pack_gpu_light_80 as *const () as usize,
                        tramp_pack_gpu_light_80,
                    ) {
                        PACK_GPU_LIGHT_80_TARGET_ADDR.store(target_addr as u64, Ordering::Release);
                        club_lights_patched += 1;
                    }
                }
            }
            {
                let target_addr = base + RVA_PACK_GPU_LIGHT_200;
                let tramp_pack_gpu_light_200 = tramp_song.add(2368);
                let cur = std::slice::from_raw_parts(target_addr as *const u8, 19);
                if cur == EXPECTED_PACK_GPU_LIGHT_200_PROLOGUE {
                    ORIG_PACK_GPU_LIGHT_200_TRAMP
                        .store(tramp_pack_gpu_light_200 as u64, Ordering::Release);
                    if patch_19_bytes(
                        target_addr,
                        hook_pack_gpu_light_200 as *const () as usize,
                        tramp_pack_gpu_light_200,
                    ) {
                        PACK_GPU_LIGHT_200_TARGET_ADDR
                            .store(target_addr as u64, Ordering::Release);
                        club_lights_patched += 1;
                    }
                }
            }
            {
                let target_addr = base + RVA_CORONAS_REGISTER;
                let tramp_coronas_register = tramp_song.add(2432);
                let cur = std::slice::from_raw_parts(target_addr as *const u8, 17);
                if cur == EXPECTED_CORONAS_REGISTER_PROLOGUE {
                    ORIG_CORONAS_REGISTER_TRAMP
                        .store(tramp_coronas_register as u64, Ordering::Release);
                    if patch_17_bytes(
                        target_addr,
                        hook_coronas_register as *const () as usize,
                        tramp_coronas_register,
                    ) {
                        CORONAS_REGISTER_TARGET_ADDR.store(target_addr as u64, Ordering::Release);
                        club_lights_patched += 1;
                    }
                }
            }
            {
                let target_addr = base + RVA_BINK_OPEN_WRAPPER;
                let tramp_bink_open = tramp_song.add(2496);
                let cur = std::slice::from_raw_parts(target_addr as *const u8, 16);
                if cur == EXPECTED_BINK_OPEN_WRAPPER_PROLOGUE {
                    ORIG_BINK_OPEN_TRAMP.store(tramp_bink_open as u64, Ordering::Release);
                    if patch_16_bytes(
                        target_addr,
                        hook_bink_open_wrapper as *const () as usize,
                        tramp_bink_open,
                    ) {
                        BINK_OPEN_TARGET_ADDR.store(target_addr as u64, Ordering::Release);
                        club_video_patched += 1;
                    }
                }
            }
            {
                let target_addr = base + RVA_BW_MOVIE_UPDATE;
                let tramp_bw_movie_update = tramp_song.add(2560);
                let cur = std::slice::from_raw_parts(target_addr as *const u8, 14);
                if cur == EXPECTED_BW_MOVIE_UPDATE_PROLOGUE {
                    ORIG_BW_MOVIE_UPDATE_TRAMP
                        .store(tramp_bw_movie_update as u64, Ordering::Release);
                    if patch_14_bytes(
                        target_addr,
                        hook_bw_movie_update as *const () as usize,
                        tramp_bw_movie_update,
                    ) {
                        BW_MOVIE_UPDATE_TARGET_ADDR.store(target_addr as u64, Ordering::Release);
                        club_video_patched += 1;
                    }
                }
            }
            {
                let target_addr = base + RVA_BW_MOVIE_DECODE;
                let tramp_bw_movie_decode = tramp_song.add(2624);
                let cur = std::slice::from_raw_parts(target_addr as *const u8, 19);
                if cur == EXPECTED_BW_MOVIE_DECODE_PROLOGUE {
                    ORIG_BW_MOVIE_DECODE_TRAMP
                        .store(tramp_bw_movie_decode as u64, Ordering::Release);
                    if patch_19_bytes(
                        target_addr,
                        hook_bw_movie_decode as *const () as usize,
                        tramp_bw_movie_decode,
                    ) {
                        BW_MOVIE_DECODE_TARGET_ADDR.store(target_addr as u64, Ordering::Release);
                        club_video_patched += 1;
                    }
                }
            }

            {
                let stub_heat_haze = tramp_song.add(2688);
                write_abs_jmp(stub_heat_haze, hook_heat_haze_render as *const () as usize);
                let site_addr = base + RVA_HEAT_HAZE_CALL;
                let cur = std::slice::from_raw_parts(site_addr as *const u8, 5);
                if cur == EXPECTED_HEAT_HAZE_CALL
                    && patch_rel32_branch(site_addr, stub_heat_haze as usize, false)
                {
                    HEAT_HAZE_CALL_ADDR.store(site_addr as u64, Ordering::Release);
                    heat_haze_patched = 1;
                }
            }

            if chain_vise_ptr_hook(
                base + RVA_UI_PIC_RESOLVE,
                PROLOGUE_OFF_UI_PIC_RESOLVE,
                hook_ui_pic_resolve as *const () as usize,
                &UI_PIC_RESOLVE_SLOT,
                &UI_PIC_RESOLVE_ORIG,
            ) {
                pic_binds_patched += 1;
            }
            if chain_vise_ptr_hook(
                base + RVA_UI_PIC_GATE1,
                PROLOGUE_OFF_UI_PIC_GATE1,
                hook_ui_pic_gate1 as *const () as usize,
                &UI_PIC_GATE1_SLOT,
                &UI_PIC_GATE1_ORIG,
            ) {
                pic_binds_patched += 1;
            }
            if chain_vise_ptr_hook(
                base + RVA_UI_PIC_GATE2,
                PROLOGUE_OFF_UI_PIC_GATE2,
                hook_ui_pic_gate2 as *const () as usize,
                &UI_PIC_GATE2_SLOT,
                &UI_PIC_GATE2_ORIG,
            ) {
                pic_binds_patched += 1;
            }

            let _ = FlushInstructionCache(GetCurrentProcess(), page, 4096);
            INSTALLED.store(true, Ordering::Release);
        }
        Ok(format!(
            "vol_db={}, emitter_mute={}/{}, radio_voices={}/{}, dance_hooks={}/21, club_lights={}/7, club_video={}/3, heat_haze={}/1, pic_binds={}/3",
            vol_patched,
            if emitter_update_patched { emitter_voice_patched } else { 0 },
            EMITTER_VOICE_SITES.len(),
            voice_patched,
            RADIO_VOICE_SITES.len(),
            genre_patched,
            club_lights_patched,
            club_video_patched,
            heat_haze_patched,
            pic_binds_patched
        ))
    }

    pub fn uninstall() {
        if !INSTALLED.swap(false, Ordering::AcqRel) {
            return;
        }
        MUTE_STOCK_RADIO.store(false, Ordering::Release);
        MUTE_WORLD_EMITTERS.store(false, Ordering::Release);
        set_wheel_pic_overrides(&[]);
        unsafe {
            unchain_vise_ptr_hook(&UI_PIC_RESOLVE_SLOT, &UI_PIC_RESOLVE_ORIG);
            unchain_vise_ptr_hook(&UI_PIC_GATE1_SLOT, &UI_PIC_GATE1_ORIG);
            unchain_vise_ptr_hook(&UI_PIC_GATE2_SLOT, &UI_PIC_GATE2_ORIG);
            restore_17_bytes(SONG_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize);
            restore_17_bytes(ARTIST_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize);
            restore_17_bytes(GENRE_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize);
            restore_14_bytes(
                VOL_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_RADIO_VOL_PROLOGUE,
            );
            for (idx, (_, orig_bytes, _)) in RADIO_VOICE_SITES.iter().enumerate() {
                restore_5_bytes(
                    VOICE_SITE_ADDRS[idx].swap(0, Ordering::AcqRel) as usize,
                    orig_bytes,
                );
            }
            for (idx, (_, orig_bytes, _)) in GENRE_INFO_CALL_SITES.iter().enumerate() {
                restore_5_bytes(
                    GENRE_SITE_ADDRS[idx].swap(0, Ordering::AcqRel) as usize,
                    orig_bytes,
                );
            }
            for (idx, (_, orig_bytes, _)) in IS_MUSIC_CALL_SITES.iter().enumerate() {
                restore_5_bytes(
                    MUSIC_SITE_ADDRS[idx].swap(0, Ordering::AcqRel) as usize,
                    orig_bytes,
                );
            }
            restore_15_bytes(
                EMITTER_UPDATE_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_EMITTER_UPDATE_PROLOGUE,
            );
            for (idx, (_, orig_bytes, _, _)) in EMITTER_VOICE_SITES.iter().enumerate() {
                restore_5_bytes(
                    EMITTER_VOICE_SITE_ADDRS[idx].swap(0, Ordering::AcqRel) as usize,
                    orig_bytes,
                );
            }
            for (idx, (_, orig_bytes)) in FIND_EMITTER_PROLOGUES.iter().enumerate() {
                restore_19_bytes(
                    FIND_EM_TARGET_ADDRS[idx].swap(0, Ordering::AcqRel) as usize,
                    orig_bytes,
                );
            }
            restore_5_bytes(
                DANCE_FIND_ST_SITE_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_DANCE_FIND_STATION_CALL,
            );
            for (idx, (_, orig_bytes, _)) in DANCE_GET_STATION_SITES.iter().enumerate() {
                restore_5_bytes(
                    DANCE_GET_ST_SITE_ADDRS[idx].swap(0, Ordering::AcqRel) as usize,
                    orig_bytes,
                );
            }
            restore_5_bytes(
                IS_MUSIC_CORE_JMP_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_IS_MUSIC_CORE_JMP,
            );
            restore_5_bytes(
                GET_TRACK_JMP_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_GET_TRACK_JMP,
            );
            restore_5_bytes(
                IS_DANCEABLE_CALL_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_IS_DANCEABLE_CALL,
            );
            restore_5_bytes(
                COND_ENT_STATION_CALL_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_COND_ENT_STATION_CALL,
            );
            restore_16_bytes(
                COND_DANCEABLE_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_COND_DANCEABLE_TRACK_PROLOGUE,
            );
            restore_16_bytes(
                COND_TRACK_TIME_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_COND_TRACK_TIME_PROLOGUE,
            );
            restore_15_bytes(
                EMITTER_VOL_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_EMITTER_VOL_PROLOGUE,
            );
            restore_5_bytes(
                QUERY_CLOSEST_ST_CALL_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_QUERY_CLOSEST_ST_CALL,
            );
            restore_15_bytes(
                PED_DANCE_REASON_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_PED_DANCE_REASON_PROLOGUE,
            );
            restore_15_bytes(
                COND_BEAT_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_COND_BEAT_TRACK_PROLOGUE,
            );
            restore_17_bytes_with(
                ADD_SCENE_LIGHT_CORE_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_ADD_SCENE_LIGHT_CORE_PROLOGUE,
            );
            restore_5_bytes(
                ADD_VOL_LIGHT_CALL_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_ADD_VOL_LIGHT_CALL,
            );
            restore_5_bytes(
                LIGHT_VFX_CALL_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_LIGHT_VFX_CALL,
            );
            restore_15_bytes(
                ADD_RENDER_LIGHT_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_ADD_RENDER_LIGHT_PROLOGUE,
            );
            restore_16_bytes(
                PACK_GPU_LIGHT_80_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_PACK_GPU_LIGHT_80_PROLOGUE,
            );
            restore_19_bytes(
                PACK_GPU_LIGHT_200_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_PACK_GPU_LIGHT_200_PROLOGUE,
            );
            restore_17_bytes_with(
                CORONAS_REGISTER_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_CORONAS_REGISTER_PROLOGUE,
            );
            restore_16_bytes(
                BINK_OPEN_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_BINK_OPEN_WRAPPER_PROLOGUE,
            );
            restore_14_bytes(
                BW_MOVIE_UPDATE_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_BW_MOVIE_UPDATE_PROLOGUE,
            );
            restore_19_bytes(
                BW_MOVIE_DECODE_TARGET_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_BW_MOVIE_DECODE_PROLOGUE,
            );
            restore_5_bytes(
                HEAT_HAZE_CALL_ADDR.swap(0, Ordering::AcqRel) as usize,
                &EXPECTED_HEAT_HAZE_CALL,
            );
            {
                let mut st = match STORM_SKY_STATE.lock() {
                    Ok(g) => g,
                    Err(e) => e.into_inner(),
                };
                restore_storm_sky_locked(&mut st);
            }
            for slot in 0..CLUB_SCREEN_COUNT {
                CLUB_MOVIE_PTRS[slot].store(0, Ordering::Release);
                CLUB_MOVIE_BINKS[slot].store(0, Ordering::Release);
                CLUB_MOVIE_TOTAL_FRAMES[slot].store(0, Ordering::Release);
            }
            let page = TRAMP_PAGE.swap(0, Ordering::AcqRel);
            if page != 0 {
                let _ = VirtualFree(page as *mut c_void, 0, MEM_RELEASE);
            }
        }
    }
}

pub fn install(base_address: u64, image_size: u64, coff_timestamp: u32) -> Result<String, String> {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        win64::install(base_address, image_size, coff_timestamp)
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        let _ = (base_address, image_size, coff_timestamp);
        Err("apenas Windows x64".into())
    }
}

pub fn uninstall() {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        win64::uninstall();
    }
}

/// Reads GTA VI `1.0.2.1` global `g_MissionFlag` (`MISC::SET_MISSION_FLAG`, RVA `0x09E40E38`).
pub fn is_mission_active() -> bool {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        if !INSTALLED.load(Ordering::Acquire) {
            return false;
        }
        let base = IMAGE_BASE.load(Ordering::Acquire) as usize;
        if base == 0 {
            return false;
        }
        unsafe { *((base + RVA_G_MISSION_FLAG) as *const u8) != 0 }
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_em(id: u64, hash: u32, vol: f32, is_ours: bool) -> ObservedWorldEmitter {
        ObservedWorldEmitter {
            emitter_id: id,
            station_hash: hash,
            vt_rva: VT_RVA_STATIC_A as u32,
            vt_kind: 1,
            x: -676.0,
            y: 499.0,
            z: 3.0,
            eff_vol: vol,
            lpf_hz: 0,
            hpf_hz: 0,
            env_wet: 0.0,
            occ_pct: 0,
            eq0_hz: 0,
            eq0_db: 0.0,
            eq0_q: 1.0,
            eq1_hz: 0,
            eq1_db: 0.0,
            eq1_q: 1.0,
            is_indoor: false,
            is_ours,
            seq: 0,
        }
    }

    #[test]
    fn world_emitter_tracker_picks_loudest_and_applies_hysteresis() {
        let t0 = Instant::now();
        let mut tr = WorldEmitterTracker::default();

        tr.record(mk_em(1, 0xAAAA_0001, 0.30, true), t0);
        let cur = tr.get_ours(t0);
        assert_eq!(cur.emitter_id, 1);
        assert!((cur.eff_vol - 0.30).abs() < 1e-4);

        // Slightly louder emitter within hysteresis window (<= +0.02, < 180ms) must not hijack.
        tr.record(mk_em(2, 0xBBBB_0002, 0.315, true), t0 + Duration::from_millis(50));
        assert_eq!(tr.get_ours(t0 + Duration::from_millis(50)).emitter_id, 1);

        // Clearly louder emitter (+0.05) replaces immediately.
        tr.record(mk_em(2, 0xBBBB_0002, 0.36, true), t0 + Duration::from_millis(60));
        assert_eq!(tr.get_ours(t0 + Duration::from_millis(60)).emitter_id, 2);

        // After 180ms without refresh on winner, another active emitter can take over.
        tr.record(mk_em(3, 0xCCCC_0003, 0.20, true), t0 + Duration::from_millis(250));
        assert_eq!(tr.get_ours(t0 + Duration::from_millis(250)).emitter_id, 3);
    }

    #[test]
    fn world_emitter_tracker_tracks_same_emitter_fade_and_expires() {
        let t0 = Instant::now();
        let mut tr = WorldEmitterTracker::default();

        tr.record(mk_em(10, 0x1111_2222, 0.50, true), t0);
        tr.record(mk_em(10, 0x1111_2222, 0.12, true), t0 + Duration::from_millis(40));
        let faded = tr.get_ours(t0 + Duration::from_millis(40));
        assert_eq!(faded.emitter_id, 10);
        assert!((faded.eff_vol - 0.12).abs() < 1e-4);

        // Same emitter dropping below 0.002 clears immediately.
        tr.record(mk_em(10, 0x1111_2222, 0.001, true), t0 + Duration::from_millis(80));
        assert_eq!(tr.get_ours(t0 + Duration::from_millis(80)).emitter_id, 0);

        // Expiration after > 380ms.
        tr.record(mk_em(11, 0x3333_4444, 0.40, true), t0 + Duration::from_millis(100));
        assert_eq!(tr.get_ours(t0 + Duration::from_millis(480)).emitter_id, 11);
        assert_eq!(tr.get_ours(t0 + Duration::from_millis(481)).emitter_id, 0);
        assert!(tr.get_any(t0 + Duration::from_millis(481)).is_none());
    }

    #[test]
    fn world_emitter_tracker_separates_ours_and_any_diagnostics() {
        let t0 = Instant::now();
        let mut tr = WorldEmitterTracker::default();

        tr.record(mk_em(1, 0x5555_6666, 0.45, false), t0);
        assert_eq!(tr.get_ours(t0).emitter_id, 0);
        assert_eq!(tr.get_any(t0).unwrap().emitter_id, 1);

        // Non-our emitter below 0.005 is ignored for diagnostics.
        tr.record(mk_em(2, 0x7777_8888, 0.004, false), t0 + Duration::from_millis(200));
        assert_eq!(tr.get_any(t0 + Duration::from_millis(200)).unwrap().emitter_id, 1);

        // Emitter retuned away from our station clears `best_ours`.
        tr.record(mk_em(3, 0x9999_0000, 0.30, true), t0 + Duration::from_millis(210));
        assert_eq!(tr.get_ours(t0 + Duration::from_millis(210)).emitter_id, 3);
        tr.record(mk_em(3, 0x9999_0001, 0.30, false), t0 + Duration::from_millis(220));
        assert_eq!(tr.get_ours(t0 + Duration::from_millis(220)).emitter_id, 0);
    }

    #[test]
    fn club_outdoor_speaker_boost_targets_only_club_dynamic_props() {
        assert_eq!(
            club_outdoor_speaker_boost_db(VT_RVA_DYNAMIC_PROP, 0x131E_8287),
            9.0
        );
        assert_eq!(
            club_outdoor_speaker_boost_db(VT_RVA_DYNAMIC_PROP, 0x231E_E310),
            9.0
        );
        assert_eq!(
            club_outdoor_speaker_boost_db(VT_RVA_DYNAMIC_PROP, 0x6A42_3E90),
            0.0
        );
        assert_eq!(
            club_outdoor_speaker_boost_db(VT_RVA_STATIC_A, 0x131E_8287),
            0.0
        );
    }

    #[test]
    fn apply_emitter_voice_db_boosts_clamps_and_respects_mute_and_silence() {
        assert_eq!(apply_emitter_voice_db(-12.0, true, 9.0), -144.0);
        assert_eq!(apply_emitter_voice_db(-100.0, false, 9.0), -100.0);
        assert_eq!(apply_emitter_voice_db(-12.0, false, 9.0), -3.0);
        assert_eq!(apply_emitter_voice_db(0.0, false, 9.0), 9.0);
        assert_eq!(apply_emitter_voice_db(6.0, false, 9.0), 12.0);
        assert_eq!(apply_emitter_voice_db(-12.0, false, 0.0), -12.0);
        assert_eq!(apply_emitter_voice_db(-12.0, false, -4.0), -16.0);
    }

    #[test]
    fn f16_to_f32_decodes_normals_zero_subnormals_and_nan() {
        assert_eq!(f16_to_f32(0x0000), 0.0);
        assert_eq!(f16_to_f32(0x3C00), 1.0);
        assert_eq!(f16_to_f32(0x3800), 0.5);
        assert_eq!(f16_to_f32(0x3400), 0.25);
        assert_eq!(f16_to_f32(0xBC00), -1.0);
        assert!(f16_to_f32(0x0001) > 0.0 && f16_to_f32(0x0001) < 1e-6);
        assert!(f16_to_f32(0x7E00).is_nan());
    }

    #[test]
    fn club_zone_classifier_separates_all_eight_nine1nine_zones() {
        assert_eq!(classify_nine1nine_zone(-686.5, 499.0, 6.0, 2), ClubZone::LeftBeams);
        assert_eq!(classify_nine1nine_zone(-675.0, 499.0, 6.0, 2), ClubZone::RightBeams);
        assert_eq!(classify_nine1nine_zone(-680.0, 504.0, 9.3, 2), ClubZone::StageOverhead);
        assert_eq!(classify_nine1nine_zone(-674.0, 491.0, 6.2, 1), ClubZone::StairsMezzanine);
        assert_eq!(classify_nine1nine_zone(-672.5, 499.0, 3.2, 4), ClubZone::VipLeds);
        assert_eq!(classify_nine1nine_zone(-680.0, 496.0, 3.2, 1), ClubZone::DancefloorFill);
        assert_eq!(classify_nine1nine_zone(-680.0, 485.0, 3.0, 4), ClubZone::BarLeds);
        assert_eq!(classify_nine1nine_zone(-680.0, 485.0, 4.5, 1), ClubZone::BarSignAndLobby);
    }

    #[test]
    fn club_time_phase_and_moment_classify_cleanly() {
        assert_eq!(club_time_phase(14), ClubTimePhase::DayLounge);
        assert_eq!(club_time_phase(19), ClubTimePhase::SunsetWarmup);
        assert_eq!(club_time_phase(23), ClubTimePhase::PrimeTime);
        assert_eq!(club_time_phase(1), ClubTimePhase::PrimeTime);
        assert_eq!(club_time_phase(-1), ClubTimePhase::PrimeTime);
        assert_eq!(club_time_phase(3), ClubTimePhase::LateAfterhours);

        assert_eq!(club_moment(0.08, 0.10), ClubMoment::Calm);
        assert_eq!(club_moment(0.30, 0.25), ClubMoment::Groove);
        assert_eq!(club_moment(0.60, 0.30), ClubMoment::Drop);
        // Single kick spike must NOT trigger Drop flicker while average energy is low.
        assert_eq!(club_moment(0.20, 0.90), ClubMoment::Groove);
    }

    #[test]
    fn club_light_override_handles_monochrome_splits_entrance_drift_and_strict_miku() {
        assert!(in_nine1nine_bounds(-686.5, 499.0, 6.0));
        assert!(!in_nine1nine_bounds(-661.1, 502.8, 2.8));
        // Mode 0 = OFF
        assert!(compute_club_light_override(0, 23, ClubLook::AllEmerald, ClubLook::AllEmerald, 1.0, -680.0, 496.0, 7.0, 0.4, 0.1, 1.0, 10.0, 2, 0.5, 0.3, 0.3, 1.0).is_none());
        // Outside NINE1NINE bounds (including alley cars at x ~ -661)
        assert!(compute_club_light_override(3, 23, ClubLook::EmeraldIceSplit, ClubLook::EmeraldIceSplit, 1.0, -661.1, 502.8, 2.8, 1.0, 0.0, 0.0, 24.6, 2, 0.5, 0.3, 0.3, 1.0).is_none());

        // Strict Miku-only rule: 13_Anime (vibe=1) WITHOUT Miku cue (0) NEVER picks MikuSignature!
        assert_ne!(select_club_look(1, 1, 0, 0, false, 5.0), ClubLook::MikuSignature);
        assert_ne!(select_club_look(1, 1, 0, 1, false, 5.0), ClubLook::MikuSignature);
        assert_ne!(select_club_look(1, 1, 0, 2, false, 5.0), ClubLook::MikuSignature);
        // Genuine Miku track (cue=1/2/3) DOES pick MikuSignature!
        assert_eq!(select_club_look(1, 1, 1, 0, false, 5.0), ClubLook::MikuSignature);
        assert_eq!(select_club_look(1, 1, 2, 0, false, 5.0), ClubLook::MikuSignature);
        assert_eq!(select_club_look(1, 1, 3, 0, false, 5.0), ClubLook::MikuSignature);
        // Per-song track_seq rotates looks without repeating back-to-back
        let l0 = select_club_look(1, 2, 0, 0, false, 5.0);
        let l1 = select_club_look(1, 2, 0, 1, false, 5.0);
        let l2 = select_club_look(1, 2, 0, 2, false, 5.0);
        assert_ne!(l0, l1);
        assert_ne!(l1, l2);

        // Velvet VIP sensual palette (vibe=5): strictly crimson/rose/gold/violet, never green/cyan/Miku
        for seq in 0..8 {
            let vl = select_club_look(1, 5, 0, seq, false, 0.0);
            assert!(matches!(
                vl,
                ClubLook::AllCrimson
                    | ClubLook::VelvetRoseSplit
                    | ClubLook::GoldCrimsonVip
                    | ClubLook::VelvetVioletRose
            ));
            let c = club_look_colors(vl);
            assert!(c.left.0 >= 0.5 && c.right.0 >= 0.85);
        }

        // Monochrome immersion: AllEmerald keeps left, right, and stage green
        let em_l = compute_club_light_override(1, 23, ClubLook::AllEmerald, ClubLook::AllEmerald, 1.0, -686.5, 499.0, 6.0, 0.4, 0.1, 1.0, 100.0, 2, 0.2, 0.0, 0.3, 1.0).unwrap();
        let em_r = compute_club_light_override(1, 23, ClubLook::AllEmerald, ClubLook::AllEmerald, 1.0, -675.0, 499.0, 6.0, 0.4, 0.1, 1.0, 100.0, 2, 0.2, 0.0, 0.3, 1.0).unwrap();
        assert!(em_l.1 > 0.8 && em_l.0 < 0.05 && em_r.1 > 0.8 && em_r.0 < 0.05);

        // Monochrome immersion: AllCrimson keeps left and right red
        let cr_l = compute_club_light_override(1, 23, ClubLook::AllCrimson, ClubLook::AllCrimson, 1.0, -686.5, 499.0, 6.0, 0.4, 0.1, 1.0, 100.0, 2, 0.2, 0.0, 0.3, 1.0).unwrap();
        let cr_r = compute_club_light_override(1, 23, ClubLook::AllCrimson, ClubLook::AllCrimson, 1.0, -675.0, 499.0, 6.0, 0.4, 0.1, 1.0, 100.0, 2, 0.2, 0.0, 0.3, 1.0).unwrap();
        assert!(cr_l.0 > 0.8 && cr_l.1 < 0.1 && cr_r.0 > 0.8 && cr_r.1 < 0.1);

        // Inside the club stays ROCK-STEADY over elapsed_s; entrance drifts smoothly!
        let beam_t0 = club_zone_rgb_for_looks(ClubLook::EmeraldIceSplit, ClubLook::EmeraldIceSplit, 1.0, 23, ClubZone::LeftBeams, 0.0);
        let beam_t5 = club_zone_rgb_for_looks(ClubLook::EmeraldIceSplit, ClubLook::EmeraldIceSplit, 1.0, 23, ClubZone::LeftBeams, 5.0);
        assert_eq!(beam_t0, beam_t5);
        let ent_t0 = club_zone_rgb_for_looks(ClubLook::EmeraldIceSplit, ClubLook::EmeraldIceSplit, 1.0, 23, ClubZone::BarSignAndLobby, 0.0);
        let ent_t4 = club_zone_rgb_for_looks(ClubLook::EmeraldIceSplit, ClubLook::EmeraldIceSplit, 1.0, 23, ClubZone::BarSignAndLobby, 4.0);
        assert_ne!(ent_t0, ent_t4);

        // EmeraldIceSplit: Left=GREEN, Right/Stairs/VIP=BLUE
        let (lr, lg, lb, _) = compute_club_light_override(3, 23, ClubLook::EmeraldIceSplit, ClubLook::EmeraldIceSplit, 1.0, -686.5, 499.0, 6.0, 0.41, 0.0, 1.0, 37381.6, 2, 0.3, 0.2, 0.3, 1.0).unwrap();
        assert!(lr < 0.01 && lg > 0.8 && lb < 0.4, "left got ({lr},{lg},{lb})");
        let (rr, rg, rb, _) = compute_club_light_override(3, 23, ClubLook::EmeraldIceSplit, ClubLook::EmeraldIceSplit, 1.0, -675.0, 499.0, 6.0, 0.41, 0.0, 1.0, 37381.6, 2, 0.3, 0.2, 0.3, 1.0).unwrap();
        assert!(rr < 0.01 && rb > 0.8 && rg < 0.5, "right got ({rr},{rg},{rb})");
        let (sr, sg, sb, _) = compute_club_light_override(3, 23, ClubLook::EmeraldIceSplit, ClubLook::EmeraldIceSplit, 1.0, -674.0, 491.0, 6.2, 0.41, 0.0, 1.0, 10.0, 1, 0.3, 0.2, 0.3, 1.0).unwrap();
        assert!(sr < 0.01 && sb > 0.8 && sg < 0.5, "stairs got ({sr},{sg},{sb})");
    }

    #[test]
    fn pack_color32_abgr_packs_little_endian_rgba_and_preserves_alpha() {
        assert_eq!(pack_color32_abgr(1.0, 0.0, 0.0, 0xAB), 0xAB00_00FF);
        assert_eq!(pack_color32_abgr(0.0, 1.0, 0.0, 0xCD), 0xCD00_FF00);
        assert_eq!(pack_color32_abgr(0.0, 0.0, 1.0, 0xEF), 0xEFFF_0000);
        assert_eq!(pack_color32_abgr(1.5, -0.5, 0.5, 0x42), 0x4280_00FF);
    }

    #[test]
    fn club_corona_color32_recolors_club_flares_and_unifies_warm_sconces() {
        let purple_abgr = pack_color32_abgr(0.41, 0.0, 1.0, 0xC8);
        let warm_abgr = pack_color32_abgr(1.0, 0.65, 0.1, 0xAA);
        // Mode 0 = OFF
        assert!(compute_club_corona_color32(0, 23, ClubLook::EmeraldIceSplit, ClubLook::EmeraldIceSplit, 1.0, -680.0, 496.0, 6.0, purple_abgr, 1.0).is_none());
        // Outside NINE1NINE bounds (including alley cars at x ~ -661)
        assert!(compute_club_corona_color32(3, 23, ClubLook::EmeraldIceSplit, ClubLook::EmeraldIceSplit, 1.0, -661.3, 503.0, 2.9, purple_abgr, 1.0).is_none());
        // Warm amber sconce corona is unified with the zone color (no yellow lens clash!)
        let warm_fixed = compute_club_corona_color32(1, 23, ClubLook::AllTurquoise, ClubLook::AllTurquoise, 1.0, -672.0, 498.0, 4.5, warm_abgr, 1.0).unwrap();
        assert_eq!((warm_fixed >> 24) & 0xFF, 0xAA);
        assert_ne!(warm_fixed, warm_abgr);
        // Mode 3 (Verde + Azul Split) matches beams: Left rail GREEN, Right rail BLUE
        let c3_left = compute_club_corona_color32(3, 23, ClubLook::EmeraldIceSplit, ClubLook::EmeraldIceSplit, 1.0, -686.5, 499.0, 6.0, purple_abgr, 1.0).unwrap();
        assert_eq!(c3_left, pack_color32_abgr(0.0, 1.0, 0.26, 0xC8));
        let c3_right = compute_club_corona_color32(3, 23, ClubLook::EmeraldIceSplit, ClubLook::EmeraldIceSplit, 1.0, -675.0, 499.0, 6.0, purple_abgr, 1.0).unwrap();
        assert_eq!(c3_right, pack_color32_abgr(0.0, 0.38, 1.0, 0xC8));
    }

    #[test]
    fn tick_club_light_clock_produces_stable_smoothed_snapshot() {
        crate::player::reset_live_beat();
        CLUB_BEAT_LAST_MS.store(0, Ordering::Release);
        CLUB_BEAT_STEP.store(0, Ordering::Release);
        CLUB_LOOK_INIT.store(false, Ordering::Release);
        tick_club_light_clock(0.016);
        let b1 = f32::from_bits(CLUB_SNAP_BASS_BITS.load(Ordering::Acquire));
        let avg1 = f32::from_bits(CLUB_SNAP_AVG_BITS.load(Ordering::Acquire));
        let blend1 = f32::from_bits(CLUB_SNAP_LOOK_BLEND_BITS.load(Ordering::Acquire));
        assert!(b1.is_finite() && (0.0..=1.0).contains(&b1));
        assert!(avg1.is_finite() && (0.0..=1.0).contains(&avg1));
        assert!(blend1.is_finite() && (0.0..=1.0).contains(&blend1));
        assert_eq!(CLUB_SNAP_MOMENT.load(Ordering::Acquire), 1);
    }

    #[test]
    fn short_breakdown_does_not_flip_the_club_look() {
        // Pausa de 5 s antes do drop: continua agitada.
        let (calm, since) = settle_club_calm(false, true, 0, 1_000);
        assert_eq!((calm, since), (false, 1_000));
        assert_eq!(settle_club_calm(false, true, since, 6_000), (false, 1_000));
        assert_eq!(settle_club_calm(false, false, since, 6_100), (false, 0));
        // Musica lenta de verdade: vira calma depois de 8 s.
        assert_eq!(settle_club_calm(false, true, 1_000, 9_000), (true, 0));
    }

    #[test]
    fn club_video_screen_names_and_theme_resolution_work() {
        assert_eq!(classify_club_screen_name("common:/movies/set_dressing/DN03B_CLB_1_MAIN.bk2"), Some(0));
        assert_eq!(classify_club_screen_name("DN03B_CLB_1_DJ.bk2"), Some(1));
        assert_eq!(classify_club_screen_name("platform:/movies/dn03b_clb_1_small.bk2"), Some(2));
        assert_eq!(classify_club_screen_name("DN03B_CLB_1_OUTSIDE"), Some(3));
        assert_eq!(classify_club_screen_name("some_other_cutscene.bk2"), None);

        // Mode 0 OFF -> stock_club (0) restores original GTA VI visuals
        assert_eq!(resolve_active_club_video_theme(0, 2, 0, false, ClubLook::AllEmerald), 0);
        // Mode 1 AUTO strict Miku rule: genuine Miku cues play Miku; non-Miku cues NEVER return 1/2/3!
        assert_eq!(resolve_active_club_video_theme(1, 1, 0, false, ClubLook::MikuSignature), 1);
        assert_eq!(resolve_active_club_video_theme(1, 2, 0, false, ClubLook::MikuSignature), 2);
        assert_eq!(resolve_active_club_video_theme(1, 3, 0, false, ClubLook::MikuSignature), 3);
        for look in [
            ClubLook::AllEmerald,
            ClubLook::AllCrimson,
            ClubLook::AllTurquoise,
            ClubLook::EmeraldIceSplit,
            ClubLook::SapphireVioletSplit,
            ClubLook::CyanMagentaSplit,
            ClubLook::GoldCrimsonVip,
        ] {
            let t = resolve_active_club_video_theme(1, 0, 1, false, look);
            assert!(!matches!(t, 1 | 2 | 3), "non-Miku look {look:?} must never pick Miku clip, got {t}");
        }
        // AllCrimson uses stock_club (0); calm GoldCrimsonVip downgrades to stock_club (0) instead of funk (6)
        assert_eq!(resolve_active_club_video_theme(1, 0, 1, false, ClubLook::AllCrimson), 0);
        assert_eq!(resolve_active_club_video_theme(1, 6, 1, true, ClubLook::GoldCrimsonVip), 0);
        assert_eq!(resolve_active_club_video_theme(1, 6, 1, false, ClubLook::GoldCrimsonVip), 6);
        // Manual modes
        assert_eq!(resolve_active_club_video_theme(2, 0, 0, true, ClubLook::AllEmerald), 1);
        assert_eq!(resolve_active_club_video_theme(3, 2, 0, true, ClubLook::AllEmerald), 4);
        assert_eq!(resolve_active_club_video_theme(5, 2, 0, true, ClubLook::AllEmerald), 5);
        assert_eq!(resolve_active_club_video_theme(5, 2, 1, true, ClubLook::AllEmerald), 0);
        assert_eq!(resolve_active_club_video_theme(6, 2, 0, true, ClubLook::AllEmerald), 6);
    }

    #[test]
    fn club_video_chapter_manifest_and_seek_logic_work() {
        let tmp = std::env::temp_dir().join(format!("vw_clips_test_{}.json", std::process::id()));
        let json = r#"{
            "screens": {
                "MAIN": { "anime_miku": [1, 240], "anime_mesmerizer": [243, 480], "vip_neon": [483, 720] },
                "SMALL": { "anime_miku": [1, 240], "baile_funk": [723, 960] }
            }
        }"#;
        std::fs::write(&tmp, json).unwrap();
        let count = load_club_video_manifest(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(count, 5);

        assert_eq!(resolve_club_chapter_range(0, 1, 960), (1, 240));
        assert_eq!(resolve_club_chapter_range(0, 2, 960), (243, 480));
        assert_eq!(resolve_club_chapter_range(0, 4, 960), (483, 720));
        // Fallback chain: anime_beam (3) -> anime_miku (1)
        assert_eq!(resolve_club_chapter_range(0, 3, 960), (1, 240));
        // Unset theme falls back to full reel
        assert_eq!(resolve_club_chapter_range(0, 5, 960), (1, 960));
        // Clamp to total_frames
        assert_eq!(resolve_club_chapter_range(2, 6, 900), (723, 900));

        // Seek decisions
        assert_eq!(should_seek_club_chapter(100, 1, 240, 960, 0), None);
        assert_eq!(should_seek_club_chapter(240, 1, 240, 960, 0), Some(1));
        assert_eq!(should_seek_club_chapter(100, 243, 480, 960, 0), Some(243));
        assert_eq!(should_seek_club_chapter(500, 243, 480, 960, 0), Some(243));
        // Full reel wraps only at final frame
        assert_eq!(should_seek_club_chapter(100, 1, 960, 960, 0), None);
        assert_eq!(should_seek_club_chapter(960, 1, 960, 960, 0), Some(1));
        // Guards: pending goto & invalid frame
        assert_eq!(should_seek_club_chapter(100, 243, 480, 960, 243), None);
        assert_eq!(should_seek_club_chapter(0, 243, 480, 960, 0), None);
        assert_eq!(should_seek_club_chapter(u32::MAX, 243, 480, 960, 0), None);

        // Clean up global table so other tests start clean
        for row in &CLUB_VIDEO_CHAPTERS {
            for cell in row {
                cell.store(0, Ordering::Release);
            }
        }
    }

    #[test]
    fn storm_sky_hashes_and_cloud_record_patch_work() {
        assert_eq!(joaat_lower_bytes(b"am_hurricane"), HASH_AM_HURRICANE);
        assert_eq!(joaat_lower_bytes(b"am_rain"), HASH_AM_RAIN);
        assert_eq!(
            joaat_lower_bytes(b"cloudMap_4_HurricaneClouds_A"),
            HASH_HURRICANE_CLOUD_A
        );
        assert_eq!(
            joaat_lower_bytes(b"cloudMap_4_HurricaneClouds_B"),
            HASH_HURRICANE_CLOUD_B
        );
        assert_ne!(HASH_AM_HEAVYRAIN, 0);
        assert_ne!(HASH_AM_THUNDER_STORM, 0);
        assert_ne!(HASH_AM_TROPICAL_STORM, 0);

        let mut orig = [0x5Au8; WX_CLOUD_STRIDE];
        orig[0..4].copy_from_slice(&0x1122_3344u32.to_le_bytes());
        orig[WX_CLOUD_MAP_A_OFF..WX_CLOUD_MAP_A_OFF + 4]
            .copy_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
        orig[WX_CLOUD_MAP_B_OFF..WX_CLOUD_MAP_B_OFF + 4]
            .copy_from_slice(&0xCAFE_BABEu32.to_le_bytes());

        let patched = patch_cloud_record_for_storm_sky(&orig);
        assert_eq!(
            u32::from_le_bytes(
                patched[WX_CLOUD_MAP_A_OFF..WX_CLOUD_MAP_A_OFF + 4]
                    .try_into()
                    .unwrap()
            ),
            HASH_HURRICANE_CLOUD_A
        );
        assert_eq!(
            u32::from_le_bytes(
                patched[WX_CLOUD_MAP_B_OFF..WX_CLOUD_MAP_B_OFF + 4]
                    .try_into()
                    .unwrap()
            ),
            HASH_HURRICANE_CLOUD_B
        );
        assert_eq!(&patched[..WX_CLOUD_MAP_A_OFF], &orig[..WX_CLOUD_MAP_A_OFF]);
        assert_eq!(
            &patched[WX_CLOUD_MAP_B_OFF + 4..],
            &orig[WX_CLOUD_MAP_B_OFF + 4..]
        );
    }

    #[test]
    fn wheel_hashes_accepts_twenty_stations() {
        let hashes: Vec<u32> = (1..=20).map(|i| 0x1000_0000 + i).collect();
        set_wheel_hashes(&hashes);
        for &h in &hashes[16..20] {
            assert!(is_our_station_hash(h));
        }
        assert!(!is_our_station_hash(0x1000_0099));
        // Restore defaults so other tests remain unaffected.
        set_wheel_hashes(&[0x8AA1_5692, 0xC93A_6878, 0xF7AA_5DA0, 0xA7E5_57A1]);
    }

    #[test]
    fn wheel_pic_overrides_handle_twenty_two_simultaneous_stations() {
        let pairs: Vec<(u64, u64)> = (1..=22)
            .map(|i| (0xA000_0000_0000_0000u64 + i, 0xB000_0000_0000_0000u64 + i))
            .collect();
        set_wheel_pic_overrides(&pairs);
        for &(asset, pic) in &pairs {
            assert_eq!(lookup_wheel_pic_override(asset), pic);
        }
        assert_eq!(lookup_wheel_pic_override(0xDEAD_BEEF), 0);

        set_wheel_pic_overrides(&pairs[..4]);
        for &(asset, pic) in &pairs[..4] {
            assert_eq!(lookup_wheel_pic_override(asset), pic);
        }
        for &(asset, _) in &pairs[4..] {
            assert_eq!(lookup_wheel_pic_override(asset), 0);
        }

        set_wheel_pic_overrides(&[]);
        assert_eq!(lookup_wheel_pic_override(pairs[0].0), 0);
    }

    #[test]
    fn parse_wheel_pic_binds_handles_hex_and_invalid_entries() {
        let entries = vec![
            "0x1111222233334444=0x5555666677778888".to_string(),
            " 0XABCD = 0xEF01 ".to_string(),
            "invalid".to_string(),
            "0x0=0x123".to_string(),
            "0x123=0x0".to_string(),
            "0xZZ=0x1".to_string(),
        ];
        let parsed = parse_wheel_pic_binds(&entries);
        assert_eq!(
            parsed,
            vec![
                (0x1111_2222_3333_4444, 0x5555_6666_7777_8888),
                (0xABCD, 0xEF01),
            ]
        );
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    #[test]
    fn resolve_vise_jmp_ptr_slot_handles_mid_prologue_and_two_hop_relays() {
        // 1. Mid-prologue inline detour (+0x12 E9 -> 12-byte unwind stub -> FF 25 00 00 00 00 <u64>)
        let mut arena = vec![0x90u8; 512];
        let base_ptr = arena.as_mut_ptr() as usize;
        let func_addr = base_ptr;
        let stub_addr = base_ptr + 128;
        let rel = (stub_addr as isize - (func_addr + 0x12 + 5) as isize) as i32;
        arena[0x12] = 0xE9;
        arena[0x13..0x17].copy_from_slice(&rel.to_le_bytes());
        // 12-byte unwind (`mov rcx, rdi; add rsp, 0x58; pop ...`) + `FF 25 00 00 00 00` + 8-byte target
        let unwind: [u8; 12] = [0x48, 0x89, 0xF9, 0x48, 0x83, 0xC4, 0x58, 0x5B, 0x5F, 0x5E, 0x41, 0x5E];
        arena[128..140].copy_from_slice(&unwind);
        arena[140..146].copy_from_slice(&[0xFF, 0x25, 0x00, 0x00, 0x00, 0x00]);
        arena[146..154].copy_from_slice(&0x1234_5678_9ABC_DEF0u64.to_le_bytes());

        let found_mid = unsafe { win64::resolve_vise_jmp_ptr_slot(func_addr, 0x12) };
        assert_eq!(found_mid, Some(base_ptr + 146));

        // 2. Two-hop thunk relay (offset-0 E9 -> FF 25 disp32 -> VISE 2-page relay FF 25 FA 0F 00 00 -> +0x1000)
        let mut arena2 = vec![0u8; 0x2000];
        let b2 = arena2.as_mut_ptr() as usize;
        let fn2 = b2;
        let teq_thunk = b2 + 0x40;
        let teq_slot = b2 + 0x80;
        let vise_relay = b2 + 0x200;
        let vise_slot = vise_relay + 0x1000;

        let rel2 = (teq_thunk as isize - (fn2 + 5) as isize) as i32;
        arena2[0] = 0xE9;
        arena2[1..5].copy_from_slice(&rel2.to_le_bytes());

        let disp1 = (teq_slot as isize - (teq_thunk + 6) as isize) as i32;
        arena2[0x40..0x42].copy_from_slice(&[0xFF, 0x25]);
        arena2[0x42..0x46].copy_from_slice(&disp1.to_le_bytes());
        arena2[0x80..0x88].copy_from_slice(&(vise_relay as u64).to_le_bytes());

        arena2[0x200..0x206].copy_from_slice(&[0xFF, 0x25, 0xFA, 0x0F, 0x00, 0x00]);
        arena2[0x1200..0x1208].copy_from_slice(&0xCAFE_BABE_1122_3344u64.to_le_bytes());

        let found_2hop = unsafe { win64::resolve_vise_jmp_ptr_slot(fn2, 0x12) };
        assert_eq!(found_2hop, Some(vise_slot));
    }
}
