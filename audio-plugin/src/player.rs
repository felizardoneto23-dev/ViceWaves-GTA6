//! Dedicated background audio playback thread using `rodio` + `symphonia`
//! + dirty-tracked TrueType UI surface renderer (`ui_render`) for lock-free VISE canvases.
//! Supports MP3, WAV, OGG, FLAC, M4A/AAC, per-podcast resume, DJ vinhetas, and game ducking.

use crate::bridge::{
    publish_state, write_footer_surface, write_header_surface, write_modal_surface,
    write_tile_surface, write_toast_surface, StorageCmdPoller, MAX_TILE_SLOTS,
};
use crate::native_meta;
use crate::stations::{
    append_world_radios, load_persisted_state, load_smart_radio_config, save_persisted_state,
    save_smart_radio_config, scan_smart_radio_pool, scan_stations, toggle_rare_vehicle_model,
    PersistedState, SavedStationProgress, SmartRadioConfig, SmartRadioPool, Station,
    StationMode, StationSummary, TrackInfo, VinhetaClip, VinhetaContext,
};
use crate::stream::{LiveStreamMeta, LiveStreamSource};
use crate::ui_render::{
    render_extra_card, render_footer, render_header, render_live_cover_art, render_slot_modal,
    render_tile_card, render_toast, render_wheel_tile, ExtraCardRenderArgs, FooterRenderArgs,
    HeaderRenderArgs, HeroSlot, SlotModalItem, SlotModalRenderArgs, TileRenderArgs,
    ExtraSpec, ToastRenderArgs, EXTRAS_ITEMS, EXTRAS_PER_PAGE, TILE_DIM,
};
use image::RgbaImage;
use crate::decode::MusicFile;
use rodio::{OutputStream, OutputStreamHandle, Sink, Source};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Lock-free real-time nightclub beat telemetry (`0.0..1.0` packed as `f32::to_bits`).
static LIVE_CLUB_BASS: AtomicU32 = AtomicU32::new(0);
static LIVE_CLUB_AIR: AtomicU32 = AtomicU32::new(0);
static LIVE_CLUB_BEAT: AtomicU32 = AtomicU32::new(0);

#[inline]
pub fn latest_live_beat() -> (f32, f32, f32) {
    (
        f32::from_bits(LIVE_CLUB_BASS.load(Ordering::Relaxed)).clamp(0.0, 1.0),
        f32::from_bits(LIVE_CLUB_AIR.load(Ordering::Relaxed)).clamp(0.0, 1.0),
        f32::from_bits(LIVE_CLUB_BEAT.load(Ordering::Relaxed)).clamp(0.0, 1.0),
    )
}

#[inline]
pub fn reset_live_beat() {
    LIVE_CLUB_BASS.store(0, Ordering::Relaxed);
    LIVE_CLUB_AIR.store(0, Ordering::Relaxed);
    LIVE_CLUB_BEAT.store(0, Ordering::Relaxed);
}

/// O grave que da para sentir (controle tremendo, luz do carro). So e calculado quando o Luau pede.
static FEEL_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Contador de pancadas de grave (24 bits de cima) e a forca da ultima (0..255).
static FEEL_KICK: AtomicU32 = AtomicU32::new(0);

/// `(contador, forca 0..1)` da ultima pancada de grave, ja com distancia e parede no caminho.
pub fn latest_kick() -> (u32, f32) {
    let k = FEEL_KICK.load(Ordering::Relaxed);
    (k >> 8, (k & 0xFF) as f32 / 255.0)
}

/// Ouve a saida pronta da musica e conta cada pancada do bumbo.
#[derive(Default)]
struct Feel {
    lp: (f32, f32),
    fast: f32,
    slow: f32,
    armed: bool,
    rest: u32,
}

impl Feel {
    const FLOOR: f32 = 0.018;

    #[inline]
    fn hear(&mut self, l: f32, r: f32, sr: f32) {
        if !FEEL_ON.load(Ordering::Relaxed) {
            return;
        }
        let a = (core::f32::consts::TAU * 110.0 / sr).min(0.5);
        self.lp.0 += a * (0.5 * (l + r) - self.lp.0);
        self.lp.1 += a * (self.lp.0 - self.lp.1);
        let v = self.lp.1.abs();
        let tau = if v > self.fast { 0.005 } else { 0.080 };
        self.fast += (v - self.fast) / (tau * sr);
        self.slow += (self.fast - self.slow) / (0.40 * sr);
        self.rest = self.rest.saturating_sub(1);
        if self.fast < self.slow * 1.05 {
            self.armed = true;
        } else if self.armed && self.rest == 0 && self.fast > self.slow * 1.30 && self.fast > Self::FLOOR {
            self.armed = false;
            self.rest = (0.18 * sr) as u32;
            let force = ((self.fast * 3.2).clamp(0.0, 1.0) * 255.0) as u32;
            let n = (FEEL_KICK.load(Ordering::Relaxed) >> 8).wrapping_add(1);
            FEEL_KICK.store((n << 8) | force, Ordering::Relaxed);
        }
    }
}

/// Maps a ViceWaves station ID to a NINE1NINE lighting vibe code:
/// `1 = Anime/Miku`, `2 = VIP/Verde+Azul`, `3 = Afterhours`, `4 = Baile Funk`,
/// `5 = Velvet/Cabaré Sensual`, `0 = Default`.
fn classify_club_station_vibe(station_id: &str) -> u32 {
    let id = station_id.to_ascii_lowercase();
    if id.contains("anime") || id.contains("miku") {
        1
    } else if id.contains("velvet") || id.contains("cabare") || id.contains("sensual") {
        5
    } else if id.contains("vip") || id.contains("subzero") || id.contains("electro") {
        2
    } else if id.contains("after") || id.contains("chill") || id.contains("lofi") {
        3
    } else if id.contains("baile") || id.contains("funk") {
        4
    } else {
        0
    }
}

/// Maps the active club track to a NINE1NINE video chapter cue:
/// `0 = follow station vibe`, `1 = anime_miku`, `2 = anime_mesmerizer`, `3 = anime_beam`, `6 = baile_funk`.
fn classify_club_video_cue(station_id: &str, title: &str, artist: &str, filename: &str) -> u32 {
    let hay = fold_query_text(&format!("{artist} {title} {filename}"));
    if hay.contains("mesmerizer") {
        2
    } else if hay.contains("miku beam") || hay.contains("magical cure") || hay.contains("sawtowne")
    {
        3
    } else if hay.contains("miku") || hay.contains("hatsune") || hay.contains("vocaloid") {
        1
    } else if is_club_funk_track(station_id, title, artist, filename) {
        6
    } else {
        0
    }
}

/// Lock-free real-time 3D spatial audio parameters (`pan` in `-1..+1`, `muffle` in `0..1`, `gain` in `0..1.25`,
/// `acoustic_mode`: `0 = CarCabin`, `1 = ClubPA`, `2 = SmallSpeaker`, `6 = carro ouvido de fora`, `reverb` in `0..0.45`)
/// shared between the engine command handler and the active `rodio` playback stream.
/// Nightclub 2x2 DJ Setlist Mixer: alternates 2 famous international club hits <-> 2 Brazilian funks.
fn is_dance_nightclub_station_id(id: &str) -> bool {
    matches!(
        id,
        "09_Balada_VIP" | "04_Afterhours" | "03_SubZero_140" | "06_Baile_da_Rua" | "01_CDR_2000"
    )
}

fn is_club_funk_track(station_id: &str, title: &str, artist: &str, filename: &str) -> bool {
    if station_id != "06_Baile_da_Rua" && station_id != "09_Balada_VIP" {
        return false;
    }
    let hay = fold_query_text(&format!("{artist} {title} {filename}"));
    if hay.starts_with("mc ") || hay.contains(" mc ") {
        return true;
    }
    const FUNK_KEYWORDS: &[&str] = &[
        "funk",
        "mtg",
        "montagem",
        "bregafunk",
        "brega funk",
        "dj topo",
        "rennan da penha",
        "dennis dj",
        "pedro sampaio",
        "niack",
        "furacao 2000",
        "gp da zl",
        "claudinho",
        "buchecha",
        "shevchenko",
        "elloco",
        "sao paulo",
        "bololo",
        "ta ok",
        "rave dua lipa",
        "light it up funk",
        "boyzinho",
        "leo santana",
        "omulu",
        "dada boladao",
        "tati zaqui",
        "jhow mc",
        "luan gomes",
        "perera dj",
        "no batidao",
        "parado no bailao",
        "gaiola",
        "sentadao",
        "pesadao",
        "talarica",
    ];
    FUNK_KEYWORDS.iter().any(|kw| hay.contains(kw))
}

fn is_club_intl_hit_track(
    station_id: &str,
    title: &str,
    artist: &str,
    filename: &str,
    duration_secs: f64,
) -> bool {
    if duration_secs > 0.0 && duration_secs < 45.0 {
        return false;
    }
    if is_club_funk_track(station_id, title, artist, filename) {
        return false;
    }
    if station_id == "09_Balada_VIP" || station_id == "04_Afterhours" {
        return true;
    }
    if station_id == "06_Baile_da_Rua" {
        let hay = fold_query_text(&format!("{artist} {title} {filename}"));
        const INTL_BANGERS: &[&str] = &[
            "in da club",
            "fe!n",
            "sicko mode",
            "niggas in paris",
            "industry baby",
            "carnival",
            "hotline bling",
            "rockstar",
            "we dem boyz",
            "black magic",
        ];
        return INTL_BANGERS.iter().any(|kw| hay.contains(kw));
    }
    false
}

fn shuffle_pairs_avoiding(
    bag: &mut Vec<(usize, usize)>,
    rng_state: &mut u64,
    avoid_first: Option<(usize, usize)>,
) {
    let n = bag.len();
    if n > 1 {
        for i in (1..n).rev() {
            let j = (xorshift64(rng_state) as usize) % (i + 1);
            bag.swap(i, j);
        }
        // `pop()` takes from the end of `bag`, so avoid putting `avoid_first` at `n - 1`.
        if let Some(av) = avoid_first {
            if bag[n - 1] == av {
                bag.swap(0, n - 1);
            }
        }
    }
}

struct SpatialControl {
    pan_bits: AtomicU32,
    muffle_bits: AtomicU32,
    gain_bits: AtomicU32,
    acoustic_mode: AtomicU32,
    reverb_bits: AtomicU32,
    native_lpf_hz: AtomicU32,
    native_hpf_hz: AtomicU32,
    fm_static_bits: AtomicU32,
    /// Batida do carro: contador nos bits altos, forca (0 a 255) nos baixos.
    crash_bits: AtomicU32,
    /// Raio perto: mesmo formato da batida, mas so um estalo.
    zap_bits: AtomicU32,
    /// Alto-falante solto de carro amassado e vento de cabine aberta (0 a 1).
    rattle_bits: AtomicU32,
    wind_bits: AtomicU32,
    /// Forma do corte grave/agudo do jogo (0 = padrao).
    native_lq_bits: AtomicU32,
    native_hq_bits: AtomicU32,
    eq0_hz: AtomicU32,
    eq0_db_bits: AtomicU32,
    eq0_q_bits: AtomicU32,
    eq1_hz: AtomicU32,
    eq1_db_bits: AtomicU32,
    eq1_q_bits: AtomicU32,
    vocal_pocket_bits: AtomicU32,
    voice_env_bits: AtomicU32,
    pos_bits: AtomicU64,
    local_pos_bits: AtomicU64,
    forced_fade_start_bits: AtomicU64,
    forced_fade_len_bits: AtomicU32,
    dj_mix_in_len_bits: AtomicU32,
    energy_dip_ready: AtomicU32,
    heartbeat: AtomicU64,
}

impl SpatialControl {
    fn new() -> Self {
        Self {
            pan_bits: AtomicU32::new(0.0f32.to_bits()),
            muffle_bits: AtomicU32::new(0.0f32.to_bits()),
            gain_bits: AtomicU32::new(1.0f32.to_bits()),
            acoustic_mode: AtomicU32::new(0),
            reverb_bits: AtomicU32::new(0.0f32.to_bits()),
            native_lpf_hz: AtomicU32::new(0),
            native_hpf_hz: AtomicU32::new(0),
            fm_static_bits: AtomicU32::new(0.0f32.to_bits()),
            crash_bits: AtomicU32::new(0),
            zap_bits: AtomicU32::new(0),
            rattle_bits: AtomicU32::new(0),
            wind_bits: AtomicU32::new(0),
            native_lq_bits: AtomicU32::new(0.0f32.to_bits()),
            native_hq_bits: AtomicU32::new(0.0f32.to_bits()),
            eq0_hz: AtomicU32::new(0),
            eq0_db_bits: AtomicU32::new(0.0f32.to_bits()),
            eq0_q_bits: AtomicU32::new(1.0f32.to_bits()),
            eq1_hz: AtomicU32::new(0),
            eq1_db_bits: AtomicU32::new(0.0f32.to_bits()),
            eq1_q_bits: AtomicU32::new(1.0f32.to_bits()),
            vocal_pocket_bits: AtomicU32::new(0.0f32.to_bits()),
            voice_env_bits: AtomicU32::new(0.0f32.to_bits()),
            pos_bits: AtomicU64::new(0.0f64.to_bits()),
            local_pos_bits: AtomicU64::new(0.0f64.to_bits()),
            forced_fade_start_bits: AtomicU64::new(0.0f64.to_bits()),
            forced_fade_len_bits: AtomicU32::new(0.0f32.to_bits()),
            dj_mix_in_len_bits: AtomicU32::new(0.0f32.to_bits()),
            energy_dip_ready: AtomicU32::new(0),
            heartbeat: AtomicU64::new(0),
        }
    }

    fn set_full(&self, pan: f32, muffle: f32, gain: f32, acoustic_mode: u8, reverb: f32) {
        self.pan_bits
            .store(pan.clamp(-1.0, 1.0).to_bits(), Ordering::Relaxed);
        self.muffle_bits
            .store(muffle.clamp(0.0, 0.95).to_bits(), Ordering::Relaxed);
        self.gain_bits
            .store(gain.clamp(0.0, 1.65).to_bits(), Ordering::Relaxed);
        self.acoustic_mode
            .store((acoustic_mode as u32).min(6), Ordering::Relaxed);
        self.reverb_bits
            .store(reverb.clamp(0.0, 0.45).to_bits(), Ordering::Relaxed);
    }

    fn set_native_filters(&self, lpf_hz: u32, hpf_hz: u32) {
        self.native_lpf_hz.store(lpf_hz, Ordering::Relaxed);
        self.native_hpf_hz.store(hpf_hz, Ordering::Relaxed);
    }

    fn set_native_q(&self, q: (f32, f32)) {
        self.native_lq_bits.store(q.0.clamp(0.0, 10.0).to_bits(), Ordering::Relaxed);
        self.native_hq_bits.store(q.1.clamp(0.0, 10.0).to_bits(), Ordering::Relaxed);
    }

    fn load_native_q(&self) -> (f32, f32) {
        (
            f32::from_bits(self.native_lq_bits.load(Ordering::Relaxed)),
            f32::from_bits(self.native_hq_bits.load(Ordering::Relaxed)),
        )
    }

    fn load_native_filters(&self) -> (u32, u32) {
        (
            self.native_lpf_hz.load(Ordering::Relaxed),
            self.native_hpf_hz.load(Ordering::Relaxed),
        )
    }

    fn set_fm_static(&self, level: f32) {
        self.fm_static_bits
            .store(level.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    fn load_fm_static(&self) -> f32 {
        f32::from_bits(self.fm_static_bits.load(Ordering::Relaxed))
    }

    /// Uma batida: o radio chia por menos de um segundo. So avisa que aconteceu; a duracao e contada
    /// dentro do som, entao nao existe "desligar o chiado" para se perder pelo caminho.
    fn crash(&self, force: f32) {
        let level = (force.clamp(0.0, 1.0) * 255.0).round() as u32;
        let seq = (self.crash_bits.load(Ordering::Relaxed) >> 8).wrapping_add(1) & 0x00FF_FFFF;
        self.crash_bits.store((seq << 8) | level, Ordering::Relaxed);
    }

    fn load_crash(&self) -> u32 {
        self.crash_bits.load(Ordering::Relaxed)
    }

    /// Um raio: estalo de estatica que termina sozinho.
    fn zap(&self, force: f32) {
        let level = (force.clamp(0.0, 1.0) * 255.0).round() as u32;
        let seq = (self.zap_bits.load(Ordering::Relaxed) >> 8).wrapping_add(1) & 0x00FF_FFFF;
        self.zap_bits.store((seq << 8) | level, Ordering::Relaxed);
    }

    fn set_car_wear(&self, rattle: f32, wind: f32) {
        self.rattle_bits.store(rattle.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        self.wind_bits.store(wind.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    fn set_native_eq(&self, eq: (u16, f32, f32, u16, f32, f32)) {
        self.eq0_hz.store(eq.0 as u32, Ordering::Relaxed);
        self.eq0_db_bits
            .store(eq.1.clamp(-18.0, 12.0).to_bits(), Ordering::Relaxed);
        self.eq0_q_bits
            .store(eq.2.clamp(0.25, 10.0).to_bits(), Ordering::Relaxed);
        self.eq1_hz.store(eq.3 as u32, Ordering::Relaxed);
        self.eq1_db_bits
            .store(eq.4.clamp(-18.0, 12.0).to_bits(), Ordering::Relaxed);
        self.eq1_q_bits
            .store(eq.5.clamp(0.25, 10.0).to_bits(), Ordering::Relaxed);
    }

    fn load_native_eq(&self) -> (u16, f32, f32, u16, f32, f32) {
        (
            self.eq0_hz.load(Ordering::Relaxed) as u16,
            f32::from_bits(self.eq0_db_bits.load(Ordering::Relaxed)),
            f32::from_bits(self.eq0_q_bits.load(Ordering::Relaxed)),
            self.eq1_hz.load(Ordering::Relaxed) as u16,
            f32::from_bits(self.eq1_db_bits.load(Ordering::Relaxed)),
            f32::from_bits(self.eq1_q_bits.load(Ordering::Relaxed)),
        )
    }

    fn load(&self) -> (f32, f32, f32) {
        (
            f32::from_bits(self.pan_bits.load(Ordering::Relaxed)),
            f32::from_bits(self.muffle_bits.load(Ordering::Relaxed)),
            f32::from_bits(self.gain_bits.load(Ordering::Relaxed)),
        )
    }

    fn load_full(&self) -> (f32, f32, f32, u8, f32) {
        (
            f32::from_bits(self.pan_bits.load(Ordering::Relaxed)),
            f32::from_bits(self.muffle_bits.load(Ordering::Relaxed)),
            f32::from_bits(self.gain_bits.load(Ordering::Relaxed)),
            self.acoustic_mode.load(Ordering::Relaxed).min(6) as u8,
            f32::from_bits(self.reverb_bits.load(Ordering::Relaxed)),
        )
    }

    fn set_pos(&self, secs: f64) {
        self.pos_bits
            .store(secs.max(0.0).to_bits(), Ordering::Relaxed);
    }

    fn load_pos(&self) -> f64 {
        f64::from_bits(self.pos_bits.load(Ordering::Relaxed))
    }

    fn set_local_pos(&self, secs: f64) {
        self.local_pos_bits
            .store(secs.max(0.0).to_bits(), Ordering::Relaxed);
    }

    fn load_local_pos(&self) -> f64 {
        f64::from_bits(self.local_pos_bits.load(Ordering::Relaxed))
    }

    fn trigger_forced_fade_out(&self, start_local_secs: f64, fade_len_secs: f32) {
        self.forced_fade_len_bits
            .store(fade_len_secs.max(1.0).to_bits(), Ordering::Relaxed);
        self.forced_fade_start_bits
            .store(start_local_secs.max(0.01).to_bits(), Ordering::Relaxed);
    }

    fn load_forced_fade_out(&self) -> (f64, f32) {
        (
            f64::from_bits(self.forced_fade_start_bits.load(Ordering::Relaxed)),
            f32::from_bits(self.forced_fade_len_bits.load(Ordering::Relaxed)),
        )
    }

    fn set_dj_mix_in(&self, fade_len_secs: f32) {
        self.dj_mix_in_len_bits
            .store(fade_len_secs.max(0.0).to_bits(), Ordering::Relaxed);
    }

    fn load_dj_mix_in(&self) -> f32 {
        f32::from_bits(self.dj_mix_in_len_bits.load(Ordering::Relaxed))
    }

    fn set_energy_dip_ready(&self, ready: bool) {
        self.energy_dip_ready
            .store(if ready { 1 } else { 0 }, Ordering::Relaxed);
    }

    fn is_energy_dip_ready(&self) -> bool {
        self.energy_dip_ready.load(Ordering::Relaxed) != 0
    }

    fn bump_heartbeat(&self) {
        self.heartbeat.fetch_add(1, Ordering::Relaxed);
    }

    fn load_heartbeat(&self) -> u64 {
        self.heartbeat.load(Ordering::Relaxed)
    }

    fn set_vocal_pocket(&self, depth: f32) {
        self.vocal_pocket_bits
            .store(depth.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    fn load_vocal_pocket(&self) -> f32 {
        f32::from_bits(self.vocal_pocket_bits.load(Ordering::Relaxed))
    }

    fn set_voice_env(&self, env: f32) {
        self.voice_env_bits
            .store(env.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    fn load_voice_env(&self) -> f32 {
        f32::from_bits(self.voice_env_bits.load(Ordering::Relaxed))
    }
}

#[inline]
pub(crate) fn xorshift64(state: &mut u64) -> u64 {
    let mut x = (*state).max(1);
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

#[inline]
fn fold_latin_char(ch: char) -> char {
    match ch {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        'ý' | 'ÿ' => 'y',
        other => other,
    }
}

/// Normalizes an artist tag into its primary artist key so solo tracks and collabs
/// (`"Linkin Park"` + `"Linkin Park & Jay-Z"`, `"Wesley Safadão"` + `"Wesley Safadão & Garota Safada"`)
/// are separated naturally in radio rotation.
pub(crate) fn primary_artist_key(artist: &str, fallback_idx: usize) -> String {
    let folded: String = artist
        .trim()
        .to_lowercase()
        .chars()
        .map(fold_latin_char)
        .collect();
    let mut cut = folded.len();
    for sep in [
        " feat.", " feat ", " ft.", " ft ", " part.", " part ", " & ", " vs.", " vs ", " x ",
        ",", "/",
    ] {
        if let Some(pos) = folded.find(sep) {
            if pos < cut {
                cut = pos;
            }
        }
    }
    let prefix = &folded[..cut];
    let mut out = String::with_capacity(prefix.len());
    let mut prev_space = true;
    for ch in prefix.chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    let clean = out.trim();
    if clean.is_empty() {
        format!("__idx_{fallback_idx}")
    } else {
        clean.to_string()
    }
}

/// Lowercases, trims, and strips Portuguese/Latin diacritics for accent-insensitive track matching.
pub(crate) fn fold_query_text(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .chars()
        .map(fold_latin_char)
        .collect()
}

/// Finds the first track in `tracks` matching `query_folded` against filename, title, artist, or `"artist - title"`.
fn find_track_index_by_query(tracks: &[TrackInfo], query_folded: &str) -> Option<usize> {
    if query_folded.is_empty() {
        return None;
    }
    tracks.iter().position(|t| {
        let fname = fold_query_text(t.path.file_name().and_then(|s| s.to_str()).unwrap_or(""));
        let title = fold_query_text(&t.title);
        let artist = fold_query_text(&t.artist);
        let combo = if artist.is_empty() {
            title.clone()
        } else {
            format!("{artist} - {title}")
        };
        fname.contains(query_folded)
            || title.contains(query_folded)
            || artist.contains(query_folded)
            || combo.contains(query_folded)
    })
}

/// Finds the first matching `(station_idx, track_idx)` across `|`-separated priority candidates.
/// Each candidate supports optional `"station_id/track_query"` syntax or falls back across all stations.
fn resolve_track_query_candidates(
    stations: &[Station],
    station_id: &str,
    track_query: &str,
) -> Option<(usize, usize)> {
    for raw_candidate in track_query.split('|') {
        let candidate = raw_candidate.trim();
        if candidate.is_empty() {
            continue;
        }
        let (search_station_opt, raw_q) = if let Some((st_part, tr_part)) = candidate.split_once('/') {
            let st_trim = st_part.trim();
            if st_trim.is_empty() {
                (None, tr_part)
            } else {
                (Some(st_trim), tr_part)
            }
        } else {
            (None, candidate)
        };

        let q = fold_query_text(raw_q);
        if q.is_empty() {
            continue;
        }

        if let Some(explicit_st) = search_station_opt {
            if let Some(sidx) = stations.iter().position(|s| s.id == explicit_st) {
                if let Some(tidx) = find_track_index_by_query(&stations[sidx].tracks, &q) {
                    return Some((sidx, tidx));
                }
            }
        } else {
            if let Some(sidx) = stations.iter().position(|s| s.id == station_id) {
                if let Some(tidx) = find_track_index_by_query(&stations[sidx].tracks, &q) {
                    return Some((sidx, tidx));
                }
            }
            for (sidx, st) in stations.iter().enumerate() {
                if let Some(tidx) = find_track_index_by_query(&st.tracks, &q) {
                    return Some((sidx, tidx));
                }
            }
        }
    }
    None
}

/// Builds a broadcast-style no-repeat permutation of `tracks`:
/// - Separates tracks from the same primary artist across up to 10 other artists, dynamically
///   clamped to each artist's sustainable stride so high-count artists never clump at the tail.
/// - Schedules every artist evenly across the full cycle instead of front-loading high-count artists.
/// - Preserves `hits/` ("Primeira Fileira") focus (`2 hits : 1 deep cut`) while jointly tracking
///   artist cooldowns across both pools so the same artist never collides across `hits/` and main.
/// - Avoids repeating the previous cycle's tail artists or tracks at the start of the new cycle.
pub(crate) fn build_smart_radio_order(
    tracks: &[TrackInfo],
    rng: &mut u64,
    avoid_tail_artists: &[String],
    avoid_tail_tracks: &[usize],
) -> Vec<usize> {
    let n = tracks.len();
    if n <= 1 {
        return (0..n).collect();
    }

    struct ArtistGroup {
        key: String,
        hits: Vec<usize>,
        others: Vec<usize>,
        total: usize,
        phase_num: u64, // 0..1000 fractional phase within artist's period
        last_pos: isize,
    }

    let mut grouped: BTreeMap<String, (Vec<usize>, Vec<usize>)> = BTreeMap::new();
    for (idx, tr) in tracks.iter().enumerate() {
        let key = primary_artist_key(&tr.artist, idx);
        let entry = grouped.entry(key).or_default();
        if tr.is_hit {
            entry.0.push(idx);
        } else {
            entry.1.push(idx);
        }
    }

    let mut groups: Vec<ArtistGroup> = grouped
        .into_iter()
        .map(|(key, (mut hits, mut others))| {
            for pool in [&mut hits, &mut others] {
                if pool.len() > 1 {
                    for i in (1..pool.len()).rev() {
                        let j = (xorshift64(rng) as usize) % (i + 1);
                        pool.swap(i, j);
                    }
                }
            }
            let total = hits.len() + others.len();
            let phase_num = if total == 1 {
                xorshift64(rng) % 1000
            } else {
                200 + (xorshift64(rng) % 600)
            };
            ArtistGroup {
                key,
                hits,
                others,
                total,
                phase_num,
                last_pos: -1000,
            }
        })
        .collect();

    if !avoid_tail_artists.is_empty() {
        let tail_len = avoid_tail_artists.len();
        for (i, akey) in avoid_tail_artists.iter().enumerate() {
            let neg_pos = (i as isize) - (tail_len as isize);
            if let Some(g) = groups.iter_mut().find(|g| &g.key == akey) {
                if neg_pos > g.last_pos {
                    g.last_pos = neg_pos;
                }
            }
        }
    }

    let total_hits: usize = groups.iter().map(|g| g.hits.len()).sum();
    let total_others: usize = groups.iter().map(|g| g.others.len()).sum();
    let mut slot_is_hit = Vec::with_capacity(n);
    {
        let mut rh = total_hits;
        let mut ro = total_others;
        while rh > 0 || ro > 0 {
            for _ in 0..2 {
                if rh > 0 {
                    slot_is_hit.push(true);
                    rh -= 1;
                }
            }
            if ro > 0 {
                slot_is_hit.push(false);
                ro -= 1;
            }
        }
    }

    let global_cap = groups.len().saturating_sub(1).min(10);
    let avoid_window = (n / 4).min(8);
    let avoid_set: HashSet<usize> = avoid_tail_tracks.iter().copied().collect();

    let mut rem_h_slots = total_hits;
    let mut rem_o_slots = total_others;
    let mut order = Vec::with_capacity(n);

    for (pos, &want_hit) in slot_is_hit.iter().enumerate() {
        let remaining_slots = n - pos;
        let pool_slots = if want_hit { rem_h_slots } else { rem_o_slots };
        let next_want_hit = slot_is_hit.get(pos + 1).copied();
        let next_pool_slots = match next_want_hit {
            Some(true) => if want_hit { rem_h_slots.saturating_sub(1) } else { rem_h_slots },
            Some(false) => if want_hit { rem_o_slots } else { rem_o_slots.saturating_sub(1) },
            None => 0,
        };

        let mut chosen_gi: Option<usize> = None;
        for strict in (0..=global_cap).rev() {
            let mut elig: Vec<usize> = groups
                .iter()
                .enumerate()
                .filter(|(_, g)| {
                    let rem_pool = if want_hit { g.hits.len() } else { g.others.len() };
                    if rem_pool == 0 {
                        return false;
                    }
                    let rem_all = g.hits.len() + g.others.len();
                    let artist_cap = (n / g.total).saturating_sub(1);
                    let rem_cap = if rem_all > 1 {
                        (remaining_slots.saturating_sub(1)) / rem_all
                    } else {
                        global_cap
                    };
                    let pool_cap = if rem_pool > 1 {
                        (pool_slots.saturating_sub(1)) / rem_pool
                    } else {
                        global_cap
                    };
                    let req_gap = strict.min(artist_cap).min(rem_cap).min(pool_cap);
                    (pos as isize) - g.last_pos > (req_gap as isize)
                })
                .map(|(gi, _)| gi)
                .collect();

            if elig.is_empty() {
                continue;
            }

            if pos < avoid_window && !avoid_set.is_empty() {
                let no_repeat: Vec<usize> = elig
                    .iter()
                    .copied()
                    .filter(|&gi| {
                        let pool = if want_hit { &groups[gi].hits } else { &groups[gi].others };
                        pool.last().map(|tid| !avoid_set.contains(tid)).unwrap_or(false)
                    })
                    .collect();
                if !no_repeat.is_empty() {
                    elig = no_repeat;
                }
            }

            // Avoid picking an artist whose sole remaining track in the NEXT slot's pool
            // would immediately force a back-to-back repeat at `pos + 1`.
            if let Some(n_hit) = next_want_hit {
                if next_pool_slots == 1 && elig.len() > 1 {
                    let safe_next: Vec<usize> = elig
                        .iter()
                        .copied()
                        .filter(|&gi| {
                            let rem_in_next = if n_hit {
                                groups[gi].hits.len().saturating_sub(usize::from(want_hit))
                            } else {
                                groups[gi].others.len().saturating_sub(usize::from(!want_hit))
                            };
                            rem_in_next == 0
                        })
                        .collect();
                    if !safe_next.is_empty() {
                        elig = safe_next;
                    }
                }
            }

            let urgent: Vec<usize> = elig
                .iter()
                .copied()
                .filter(|&gi| {
                    let g = &groups[gi];
                    let rem_pool = if want_hit { g.hits.len() } else { g.others.len() };
                    let rem_all = g.hits.len() + g.others.len();
                    let stride = (n / g.total).saturating_sub(1).max(2);
                    (rem_pool >= 2 && (rem_pool - 1) * 2 + 1 >= pool_slots)
                        || (rem_all >= 2 && (rem_all - 1) * stride + 1 >= remaining_slots)
                })
                .collect();
            let candidates = if urgent.is_empty() { &elig } else { &urgent };

            let mut best_gi = candidates[0];
            let mut best_score = i64::MIN;
            let mut best_rem = 0usize;
            let mut best_tie = 0u64;
            for &gi in candidates {
                let g = &groups[gi];
                let rem_all = g.hits.len() + g.others.len();
                let played = g.total - rem_all;
                // Scaled integer behindness: (pos / n) - ((played + phase) / total)
                // Multiply both sides by (n * total * 1000) to avoid floats completely.
                let lhs = (pos as i64) * (g.total as i64) * 1000;
                let rhs = ((played as i64) * 1000 + (g.phase_num as i64)) * (n as i64);
                let behindness = lhs - rhs;
                let tie = xorshift64(rng);
                if behindness > best_score
                    || (behindness == best_score
                        && (rem_all > best_rem || (rem_all == best_rem && tie > best_tie)))
                {
                    best_score = behindness;
                    best_rem = rem_all;
                    best_tie = tie;
                    best_gi = gi;
                }
            }

            chosen_gi = Some(best_gi);
            break;
        }

        let gi = chosen_gi.unwrap_or_else(|| {
            groups
                .iter()
                .position(|g| {
                    if want_hit {
                        !g.hits.is_empty()
                    } else {
                        !g.others.is_empty()
                    }
                })
                .unwrap_or(0)
        });
        let tid_opt = if want_hit {
            groups[gi].hits.pop()
        } else {
            groups[gi].others.pop()
        };
        if let Some(track_idx) = tid_opt {
            order.push(track_idx);
            groups[gi].last_pos = pos as isize;
        }
        if want_hit {
            rem_h_slots = rem_h_slots.saturating_sub(1);
        } else {
            rem_o_slots = rem_o_slots.saturating_sub(1);
        }
    }

    order
}

fn extract_tail_history(tracks: &[TrackInfo], order: &[usize]) -> (Vec<String>, Vec<usize>) {
    let artist_tail_len = order.len().min(8);
    let track_tail_len = (order.len() / 4).min(8);
    let avoid_artists = order[order.len().saturating_sub(artist_tail_len)..]
        .iter()
        .filter_map(|&idx| tracks.get(idx).map(|tr| primary_artist_key(&tr.artist, idx)))
        .collect();
    let avoid_tracks = order[order.len().saturating_sub(track_tail_len)..].to_vec();
    (avoid_artists, avoid_tracks)
}

/// Computes broadcast DJ talk-over / crossfade lead times `(outro_lead_secs, next_intro_lead_secs)`.
/// - `outro_lead_secs`: seconds before the ending track finishes to start the DJ vinheta.
/// - `next_intro_lead_secs`: seconds before the DJ vinheta ends to start fading in the next track.
fn compute_vinheta_timings(song_dur: f64, vinheta_dur: f64) -> (f64, f64) {
    let outro_lead_secs = if song_dur >= 10.0 {
        (song_dur * 0.25).clamp(1.5, 4.5)
    } else {
        0.0
    };
    let next_intro_lead_secs = if vinheta_dur <= 0.1 {
        1.5
    } else if vinheta_dur <= 1.2 {
        0.5
    } else {
        (vinheta_dur * 0.45).clamp(0.8, 2.4)
    };
    (outro_lead_secs, next_intro_lead_secs)
}

fn default_unknown_hour() -> i32 {
    -1
}

/// Live gameplay state reported by `luau/vicewaves.luau` for contextual DJ selection.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GameContext {
    pub hour: i32,
    pub rain: f32,
    pub speed_kmh: f32,
    pub wanted: i32,
    pub in_vehicle: bool,
    pub in_club: bool,
    pub vehicle_model: String,
    pub vehicle_id: u64,
    pub vehicle_is_rare: bool,
    pub airborne: bool,
    pub stunt_jump: bool,
    pub slow_mo: bool,
    pub crash_pulse: u64,
    pub speaker_active: bool,
    pub headphones_active: bool,
    /// Alguem falando: Lucia/passageiro, conversa de missao, o jogador ou cena (vem do luau).
    pub dialogue: bool,
}

impl Default for GameContext {
    fn default() -> Self {
        Self {
            hour: -1,
            rain: 0.0,
            speed_kmh: 0.0,
            wanted: 0,
            in_vehicle: false,
            in_club: false,
            vehicle_model: String::new(),
            vehicle_id: 0,
            vehicle_is_rare: false,
            airborne: false,
            stunt_jump: false,
            slow_mo: false,
            crash_pulse: 0,
            speaker_active: false,
            headphones_active: false,
            dialogue: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingSmartScene {
    RareCarRace,
    ChaseEscaped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RareCarAction {
    Ignore,
    TriggerNow,
    QueueOutro,
}

/// Salto mais curto que isso no ar (e sem stunt jump) e lombada: nao vale comentario.
const JUMP_MIN_AIRTIME_SECS: f64 = 1.5;
/// Salto "monstruoso": muito tempo no ar ou salto de acrobacia do jogo.
const JUMP_BIG_AIRTIME_SECS: f64 = 2.8;
/// Chance de o DJ comentar um salto normal / grande (nem todo salto ganha fala).
const JUMP_COMMENT_CHANCE_NORMAL: f64 = 0.5;
const JUMP_COMMENT_CHANCE_BIG: f64 = 0.85;
/// Espera depois do pouso antes de comentar (sorteada nessa faixa, para nao soar robotico).
const JUMP_COMMENT_DELAY_MIN_SECS: f64 = 3.0;
const JUMP_COMMENT_DELAY_SPAN_SECS: f64 = 5.0;
/// Se nao achou um momento calmo ate aqui depois do pouso, desiste: comentario atrasado soa errado.
const JUMP_COMMENT_GIVE_UP_SECS: f64 = 20.0;

/// Fala do DJ no meio da musica: a musica desce ate aqui (fica audivel por baixo da voz)...
const VOICE_OVER_DUCK_LEVEL: f32 = 0.35;
/// Quanto tempo a musica atual leva para sumir antes de uma troca no meio da faixa.
const SCENE_HANDOVER_FADE_SECS: f64 = 1.6;
/// Depois de o jogador escolher uma radio, o DJ espera isso antes de trocar a musica por cena.
const SCENE_RESPECT_TUNE_SECS: f64 = 20.0;
/// ...em uma descida suave dessa duracao...
/// (1,5 s: descida que se percebe, como mesa de radio; com 0,8 s a voz parecia entrar de uma vez)
const VOICE_OVER_FADE_SECS: f64 = 1.5;
/// ...e a voz so entra depois que a musica ja baixou (o locutor "chega no microfone"): em 1,3 s a
/// curva suave ja desceu ~90% do caminho.
const VOICE_OVER_PREROLL_SECS: f64 = 1.3;
/// Depois que a conversa do jogo termina, o DJ ainda espera isso antes de poder falar.
const DIALOGUE_DJ_HOLD_SECS: f64 = 4.0;
/// Escapou da policia: o DJ comenta logo, ou nao comenta. Um "despistou!" minutos depois soa errado.
const CHASE_ESCAPED_EXPIRES_SECS: f64 = 40.0;
/// Saiu do carro no meio de uma fala: se voltar depois disso, a fala velha nao continua.
const PAUSED_VOICE_EXPIRES_SECS: f64 = 6.0;
/// Se a conversa comeca com o DJ falando, a voz dele some nesse tempo (o jogo tem prioridade).
const DIALOGUE_DJ_FADE_OUT_SECS: f64 = 0.6;

/// O DJ fica quieto durante dialogo do jogo e um pouco depois dele.
fn dialogue_blocks_dj(dialogue_now: bool, last_dialogue_at: f64, now: f64) -> bool {
    dialogue_now || now - last_dialogue_at < DIALOGUE_DJ_HOLD_SECS
}

/// Um salto que acabou de pousar.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LandedJump {
    landed_at: f64,
    airtime: f64,
    stunt: bool,
}

/// Comentario de salto esperando o momento calmo.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PendingJumpComment {
    speak_at: f64,
    expires_at: f64,
    airtime: f64,
    stunt: bool,
}

/// Acompanha saltos de rampa/acrobacia. O DJ nao comenta no meio da acao: o salto fica guardado,
/// espera alguns segundos com o carro no chao e calmo, junta saltos seguidos num comentario so
/// e desiste se a calma nao chegar. Tambem evita que o pouso dispare a vinheta de batida.
#[derive(Debug, Default, Clone)]
struct AirJumpTracker {
    active_since_secs: Option<f64>,
    saw_stunt_or_slow_mo: bool,
    pending: Option<PendingJumpComment>,
    crash_suppress_until: f64,
}

fn jump_is_notable(airtime: f64, stunt: bool) -> bool {
    stunt || airtime >= JUMP_MIN_AIRTIME_SECS
}

fn jump_comment_chance(airtime: f64, stunt: bool) -> f64 {
    if stunt || airtime >= JUMP_BIG_AIRTIME_SECS {
        JUMP_COMMENT_CHANCE_BIG
    } else {
        JUMP_COMMENT_CHANCE_NORMAL
    }
}

impl AirJumpTracker {
    /// Atualiza com o estado do jogo. Devolve o salto quando o carro pousa.
    fn update(
        &mut self,
        in_vehicle: bool,
        airborne: bool,
        stunt_jump: bool,
        slow_mo: bool,
        now: f64,
    ) -> Option<LandedJump> {
        if !in_vehicle {
            self.active_since_secs = None;
            self.saw_stunt_or_slow_mo = false;
            self.pending = None;
            return None;
        }
        // Salto so comeca com o carro fora do chao em velocidade (o luau so marca `airborne`
        // acima de 65 km/h). Camera lenta sozinha vem de roda de armas/radio, celular, menu ou
        // cena: com o carro parado na garagem isso disparava a vinheta de salto. Camera lenta
        // e stunt jump so prolongam um salto que ja comecou no ar.
        let in_jump = airborne || (self.active_since_secs.is_some() && (stunt_jump || slow_mo));
        if in_jump {
            if self.active_since_secs.is_none() {
                self.active_since_secs = Some(now);
            }
            if stunt_jump || slow_mo {
                self.saw_stunt_or_slow_mo = true;
            }
            return None;
        }
        let started = self.active_since_secs.take()?;
        let airtime = now - started;
        let stunt = std::mem::take(&mut self.saw_stunt_or_slow_mo);
        if stunt || airtime >= 1.1 {
            self.crash_suppress_until = now + 3.0;
        }
        Some(LandedJump { landed_at: now, airtime, stunt })
    }

    /// Decide se o salto ganha comentario e quando. `roll` em 0..1 (sorteio da chance),
    /// `delay` em segundos depois do pouso. Saltos seguidos viram um comentario so, sobre o maior,
    /// e o relogio de espera recomeca do ultimo pouso.
    fn schedule(&mut self, jump: LandedJump, roll: f64, delay: f64) {
        let (airtime, stunt) = match self.pending {
            Some(p) => (p.airtime.max(jump.airtime), p.stunt || jump.stunt),
            None => (jump.airtime, jump.stunt),
        };
        if !jump_is_notable(airtime, stunt) {
            return;
        }
        if self.pending.is_none() && roll >= jump_comment_chance(airtime, stunt) {
            return;
        }
        self.pending = Some(PendingJumpComment {
            speak_at: jump.landed_at + delay,
            expires_at: jump.landed_at + JUMP_COMMENT_GIVE_UP_SECS,
            airtime,
            stunt,
        });
    }

    #[cfg(test)]
    fn is_crash_suppressed(&self, now: f64) -> bool {
        now < self.crash_suppress_until
    }

    /// Hora de comentar: passou a espera, carro no chao, sem camera lenta e `calm` (sem batida recente).
    fn is_ready(
        &mut self,
        in_vehicle: bool,
        airborne: bool,
        stunt_jump: bool,
        slow_mo: bool,
        calm: bool,
        now: f64,
    ) -> bool {
        let Some(p) = self.pending else {
            return false;
        };
        if now > p.expires_at {
            self.pending = None;
            return false;
        }
        in_vehicle && !airborne && !stunt_jump && !slow_mo && calm && now >= p.speak_at
    }

    fn consume_ready(&mut self) {
        self.pending = None;
    }
}

#[derive(Clone)]
enum ForcedNextTrack {
    Station(usize, usize),
    External(TrackInfo),
}

fn is_context_allowed_in_env(ctx: VinhetaContext, g: &GameContext, acoustic_mode: u8) -> bool {
    // Nightclubs, parties, and portable/world speakers (`acoustic_mode == 1 | 2` or `speaker_active`)
    // play continuous non-stop music with zero DJ vinheta voices.
    if !allow_vinhetas_for_mode(g.in_club, acoustic_mode) || g.speaker_active {
        return false;
    }
    if matches!(ctx, VinhetaContext::PodcastIntro | VinhetaContext::PodcastOutro) {
        return false;
    }
    if g.headphones_active && !g.in_vehicle {
        return matches!(
            ctx,
            VinhetaContext::General
                | VinhetaContext::Headphones
                | VinhetaContext::Wanted
                | VinhetaContext::Rain
                | VinhetaContext::Night
                | VinhetaContext::LateNight
                | VinhetaContext::Morning
                | VinhetaContext::Afternoon
        );
    }
    !matches!(ctx, VinhetaContext::Speaker | VinhetaContext::Headphones)
}

#[allow(clippy::too_many_arguments)]
fn decide_rare_car_action(
    smart_enabled: bool,
    in_vehicle: bool,
    is_rare: bool,
    vehicle_id: u64,
    seen_vehicle_ids: &[u64],
    now_secs: f64,
    last_scene_secs: f64,
    scene_cooldown_secs: f64,
    track_elapsed_secs: f64,
    station_tuned_at_secs: f64,
) -> RareCarAction {
    if !smart_enabled || !in_vehicle || !is_rare {
        return RareCarAction::Ignore;
    }
    if vehicle_id != 0 && seen_vehicle_ids.contains(&vehicle_id) {
        return RareCarAction::Ignore;
    }
    if now_secs - last_scene_secs < scene_cooldown_secs {
        return RareCarAction::Ignore;
    }
    if track_elapsed_secs <= 14.0 || now_secs - station_tuned_at_secs <= 14.0 {
        RareCarAction::TriggerNow
    } else {
        RareCarAction::QueueOutro
    }
}

/// Subtle overlap lead when starting a Podcast episode underneath its opening/transition jingle.
fn compute_podcast_intro_lead(vinheta_dur: f64) -> f64 {
    if vinheta_dur <= 0.1 {
        0.9
    } else if vinheta_dur <= 1.2 {
        0.35
    } else {
        (vinheta_dur * 0.22).clamp(0.6, 1.4)
    }
}

/// Returns `true` when a station's DJ cast is isolated and must never receive
/// generic `_smart` fallback clips (e.g. friend's stations, podcasts, classical, focus,
/// `.exclusive` marker, or curated casts with 8+ own vinhetas).
fn station_isolates_dj_cast(stations_dir: &Path, st: &Station) -> bool {
    if st.mode == StationMode::Podcast {
        return true;
    }
    if stations_dir.join(&st.id).join("vinhetas").join(".exclusive").exists() {
        return true;
    }
    if st.vinhetas.len() >= 8 {
        return true;
    }
    matches!(
        st.id.as_str(),
        "12_MPBrazil" | "16_Samba_e_Pagode" | "18_Sinfonia_do_Abismo" | "07_Modo_Foco"
    )
}

/// Radios que nunca recebem o boletim do tempo: podcast, ao vivo, classica, foco e as de elenco proprio.
fn refuses_bulletin(stations_dir: &Path, st: &Station) -> bool {
    st.mode != StationMode::Radio
        || st.is_live
        || st.club
        || stations_dir.join(&st.id).join("vinhetas").join(".exclusive").exists()
        || matches!(
            st.id.as_str(),
            "12_MPBrazil" | "16_Samba_e_Pagode" | "18_Sinfonia_do_Abismo" | "07_Modo_Foco"
        )
}

/// Returns `true` when DJ vinhetas are allowed for the current playback mode.
/// Personal listening (`CarCabin = 0`, `Headphones = 5`) allows DJ voices.
/// Nightclubs (`in_club`, `ClubPA = 1`) and world/venue speakers (`2..=4`) play non-stop music.
fn allow_vinhetas_for_mode(in_club: bool, acoustic_mode: u8) -> bool {
    !in_club && matches!(acoustic_mode, 0 | 5 | 6)
}

const GRID_COLS: usize = 6;

/// Radios da fileira de baixo do F3 em cada modo (tecla Q): "mundo" mostra so as ao vivo e os
/// outros so as do mod. O Luau (`visible_stations`) aplica a mesma regra.
fn stations_shown_in_mode(wheel_mode: &str, is_live: impl Iterator<Item = bool>) -> Vec<usize> {
    let want_live = wheel_mode == "mundo";
    is_live
        .enumerate()
        .filter(|&(_, live)| live == want_live)
        .map(|(i, _)| i)
        .collect()
}

/// Maps visible grid stations (after category filter + scroll row) into the 12 tile canvas slots
/// so 13+ stations render cleanly without exceeding VISE's 16-canvas limit.
/// Each station uses a stable slot (`pos % max_slots`) so adjacent pages keep identical slots.
fn compute_visible_tile_slots(
    station_categories: &[&str],
    active_category: usize,
    scroll_row: usize,
    max_slots: usize,
) -> Vec<(usize, usize)> {
    if max_slots == 0 || station_categories.is_empty() {
        return Vec::new();
    }
    if station_categories.len() <= max_slots {
        return (0..station_categories.len()).enumerate().collect();
    }
    let mut cats: Vec<&str> = vec!["Todas"];
    for &c in station_categories {
        if !c.is_empty() && !cats.contains(&c) {
            cats.push(c);
        }
    }
    let filtered: Vec<usize> = if active_category == 0 || active_category >= cats.len() {
        (0..station_categories.len()).collect()
    } else {
        let target = cats[active_category];
        station_categories
            .iter()
            .enumerate()
            .filter(|(_, &c)| c == target)
            .map(|(i, _)| i)
            .collect()
    };
    if filtered.len() <= max_slots {
        return filtered.into_iter().enumerate().collect();
    }
    let start = scroll_row
        .saturating_mul(GRID_COLS)
        .min(filtered.len().saturating_sub(max_slots));
    filtered
        .into_iter()
        .enumerate()
        .skip(start)
        .take(max_slots)
        .map(|(pos, sidx)| (pos % max_slots, sidx))
        .collect()
}

const VINHETA_CLIP_MIN_COOLDOWN_SECS: f64 = 420.0;
/// Acima disso a vinheta e uma piada/fala longa: ouvida com atencao, cansa rapido se repetir.
const VINHETA_LONG_CLIP_SECS: f64 = 8.0;
/// Piada longa so volta depois de 3 h de radio tocando (somando sessoes, pelo diario do ouvinte).
const VINHETA_LONG_REST_SECS: f64 = 3.0 * 3600.0;

/// Quanto tempo de escuta a vinheta descansa antes de poder tocar de novo.
fn vinheta_rest_secs(duration_secs: f64) -> f64 {
    if duration_secs > VINHETA_LONG_CLIP_SECS {
        VINHETA_LONG_REST_SECS
    } else {
        VINHETA_CLIP_MIN_COOLDOWN_SECS
    }
}

fn vinheta_context_cooldown_secs(ctx: VinhetaContext) -> f64 {
    match ctx {
        VinhetaContext::RareCar => 480.0,
        VinhetaContext::ChaseEscaped => 240.0,
        VinhetaContext::Speaker | VinhetaContext::Headphones => 240.0,
        VinhetaContext::AirJump | VinhetaContext::Crash => 180.0,
        VinhetaContext::Wanted => 120.0,
        VinhetaContext::HighSpeed => 150.0,
        VinhetaContext::Driving => 300.0,
        VinhetaContext::Club => 180.0,
        VinhetaContext::Rain => 300.0,
        VinhetaContext::Night
        | VinhetaContext::LateNight
        | VinhetaContext::Morning
        | VinhetaContext::Afternoon => 360.0,
        VinhetaContext::General | VinhetaContext::PodcastIntro | VinhetaContext::PodcastOutro => 0.0,
    }
}

/// Tira do diario o que ja descansou o tempo maximo (nao bloqueia mais nada) e entradas
/// do futuro (diario de outro PC ou relogio zerado), para o arquivo nao crescer sem fim.
fn prune_heard_at(heard_at: &mut HashMap<String, f64>, listen_now: f64) {
    heard_at.retain(|_, &mut t| t <= listen_now && listen_now - t < VINHETA_LONG_REST_SECS);
}

fn is_vinheta_clip_on_cooldown(
    clip: &VinhetaClip,
    clip_last_used: &HashMap<PathBuf, f64>,
    now_secs: f64,
) -> bool {
    clip_last_used
        .get(&clip.track.path)
        .map(|&last| now_secs - last < vinheta_rest_secs(clip.track.duration_secs))
        .unwrap_or(false)
}

fn active_context_weight(ctx: VinhetaContext, g: &GameContext) -> Option<i32> {
    match ctx {
        VinhetaContext::RareCar => (g.in_vehicle && g.vehicle_is_rare).then_some(130),
        VinhetaContext::ChaseEscaped => None,
        VinhetaContext::AirJump => None,
        VinhetaContext::Crash => (g.in_vehicle && g.crash_pulse > 0).then_some(105),
        VinhetaContext::Wanted => (g.wanted > 0).then_some(110),
        VinhetaContext::Club => g.in_club.then_some(100),
        VinhetaContext::HighSpeed => (g.in_vehicle && g.speed_kmh >= 135.0).then_some(90),
        VinhetaContext::Speaker => g.speaker_active.then_some(85),
        VinhetaContext::Headphones => (g.headphones_active && !g.in_vehicle).then_some(85),
        VinhetaContext::Rain => (g.rain >= 0.22).then_some(80),
        VinhetaContext::Night => {
            (g.hour >= 0 && (g.hour >= 19 || g.hour <= 4)).then_some(65)
        }
        VinhetaContext::LateNight => (g.hour == 23 || (0..=4).contains(&g.hour)).then_some(70),
        VinhetaContext::Morning => (5..=11).contains(&g.hour).then_some(65),
        VinhetaContext::Afternoon => (12..=18).contains(&g.hour).then_some(65),
        VinhetaContext::Driving => g.in_vehicle.then_some(45),
        VinhetaContext::General => Some(20),
        VinhetaContext::PodcastIntro | VinhetaContext::PodcastOutro => None,
    }
}

fn push_recent_vinheta(recent: &mut Vec<PathBuf>, path: PathBuf) {
    recent.retain(|p| p != &path);
    recent.push(path);
    if recent.len() > 128 {
        let excess = recent.len() - 128;
        recent.drain(0..excess);
    }
}

fn recent_vinheta_penalty(path: &PathBuf, recent_paths: &[PathBuf], total_clips: usize) -> i32 {
    if total_clips <= 1 {
        return 0;
    }
    if recent_paths.last() == Some(path) {
        return -1000;
    }
    if let Some(pos) = recent_paths.iter().position(|p| p == path) {
        let dist_from_end = (recent_paths.len() - pos) as i32;
        return -(700 - (dist_from_end * 8).min(120));
    }
    0
}

fn score_radio_vinhetas(
    vinhetas: &[VinhetaClip],
    ctx: &GameContext,
    context_last_used: &HashMap<VinhetaContext, f64>,
    clip_last_used: &HashMap<PathBuf, f64>,
    recent_paths: &[PathBuf],
    now_secs: f64,
    require_specific: bool,
    enforce_cooldowns: bool,
) -> Vec<(usize, i32)> {
    let mut scored = Vec::new();
    for (idx, clip) in vinhetas.iter().enumerate() {
        if is_vinheta_clip_on_cooldown(clip, clip_last_used, now_secs) {
            continue;
        }
        let has_non_podcast_tag = clip.contexts.iter().any(|&c| {
            !matches!(
                c,
                VinhetaContext::PodcastIntro | VinhetaContext::PodcastOutro
            )
        });
        if !has_non_podcast_tag {
            continue;
        }

        let specific: Vec<VinhetaContext> = clip
            .contexts
            .iter()
            .copied()
            .filter(|&c| {
                !matches!(
                    c,
                    VinhetaContext::General
                        | VinhetaContext::PodcastIntro
                        | VinhetaContext::PodcastOutro
                )
            })
            .collect();
        let env_ok = clip
            .contexts
            .iter()
            .all(|&c| is_context_allowed_in_env(c, ctx, if ctx.speaker_active { 2 } else { 0 }));
        if !env_ok {
            continue;
        }

        let base_score = if !specific.is_empty() {
            let mut sum = 0i32;
            let mut all_active = true;
            let mut any_off_cooldown = false;
            for &sc in &specific {
                match active_context_weight(sc, ctx) {
                    Some(w) => sum += w,
                    None => {
                        all_active = false;
                        break;
                    }
                }
                if !enforce_cooldowns {
                    any_off_cooldown = true;
                } else {
                    let cd = vinheta_context_cooldown_secs(sc);
                    let last = context_last_used.get(&sc).copied().unwrap_or(-9_999.0);
                    if now_secs - last >= cd {
                        any_off_cooldown = true;
                    }
                }
            }
            if !all_active || !any_off_cooldown {
                continue;
            }
            sum + if specific.len() >= 2 { 40 } else { 0 }
        } else if require_specific {
            continue;
        } else {
            20
        };

        let penalty = recent_vinheta_penalty(&clip.track.path, recent_paths, vinhetas.len());
        scored.push((idx, base_score + penalty));
    }
    scored
}

fn pick_from_scored(scored: &[(usize, i32)], rng_state: &mut u64) -> Option<usize> {
    let max_score = scored.iter().map(|&(_, s)| s).max()?;
    let top: Vec<usize> = scored
        .iter()
        .filter_map(|&(idx, s)| (s >= max_score - 5).then_some(idx))
        .collect();
    if top.is_empty() {
        None
    } else {
        let pick = (xorshift64(rng_state) as usize) % top.len();
        Some(top[pick])
    }
}

fn select_radio_vinheta_idx_with_cooldown(
    vinhetas: &[VinhetaClip],
    ctx: &GameContext,
    context_last_used: &HashMap<VinhetaContext, f64>,
    clip_last_used: &HashMap<PathBuf, f64>,
    recent_paths: &[PathBuf],
    now_secs: f64,
    require_specific: bool,
    rng_state: &mut u64,
) -> Option<usize> {
    if vinhetas.is_empty() {
        return None;
    }
    let strict = score_radio_vinhetas(
        vinhetas,
        ctx,
        context_last_used,
        clip_last_used,
        recent_paths,
        now_secs,
        require_specific,
        true,
    );
    if let Some(pick) = pick_from_scored(&strict, rng_state) {
        return Some(pick);
    }
    if require_specific {
        return None;
    }
    let relaxed = score_radio_vinhetas(
        vinhetas,
        ctx,
        context_last_used,
        clip_last_used,
        recent_paths,
        now_secs,
        false,
        false,
    );
    // Nada combina com o momento: o DJ fica quieto. (Antes pegava qualquer fala que sobrasse, e
    // com as comuns descansando saia "que chuva" com sol e "boa noite" de dia.)
    pick_from_scored(&relaxed, rng_state)
}

#[cfg(test)]
fn select_radio_vinheta_idx(
    vinhetas: &[VinhetaClip],
    ctx: &GameContext,
    context_last_used: &HashMap<VinhetaContext, f64>,
    recent_paths: &[PathBuf],
    now_secs: f64,
    require_specific: bool,
    rng_state: &mut u64,
) -> Option<usize> {
    let no_clip_cd = HashMap::new();
    select_radio_vinheta_idx_with_cooldown(
        vinhetas,
        ctx,
        context_last_used,
        &no_clip_cd,
        recent_paths,
        now_secs,
        require_specific,
        rng_state,
    )
}

fn select_podcast_vinheta_idx(
    vinhetas: &[VinhetaClip],
    preferred: VinhetaContext,
    recent_paths: &[PathBuf],
    rng_state: &mut u64,
) -> Option<usize> {
    if vinhetas.is_empty() {
        return None;
    }
    let mut scored = Vec::with_capacity(vinhetas.len());
    for (idx, clip) in vinhetas.iter().enumerate() {
        let base = if clip.contexts.contains(&preferred) {
            100
        } else if clip.contexts.contains(&VinhetaContext::PodcastIntro) {
            60
        } else if clip.contexts.contains(&VinhetaContext::General) {
            30
        } else {
            10
        };
        let penalty = recent_vinheta_penalty(&clip.track.path, recent_paths, vinhetas.len());
        scored.push((idx, base + penalty));
    }
    pick_from_scored(&scored, rng_state)
}

/// Hora do relogio do PC, em segundos.
fn unix_now_secs() -> f64 {
    std::time::UNIX_EPOCH.elapsed().map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// Onde a musica gancho comeca: 2% a 8% da faixa (pega a introducao, ainda soa "ao vivo").
fn hook_start_offset(dur: f64, rand: u64) -> f64 {
    if dur <= 24.0 {
        return 0.0;
    }
    dur * (0.02 + (rand % 60) as f64 / 1000.0)
}

/// Live simulated 24/7 FM broadcast timeline per `mode = radio` station so stations keep advancing
/// continuously in the background while you tune across the radio dial (just like real GTA radios!).
#[derive(Clone)]
struct RadioClock {
    order: Vec<usize>,
    cursor: usize,
    track_started_at: Instant,
    paused_elapsed: Option<f64>,
}

impl RadioClock {
    /// Passa para `tidx` agora sem jogar fora o que ainda ia tocar. (Antes o cursor pulava ate a
    /// posicao dela na fila, e tudo que estava no caminho ficava sem tocar.)
    fn jump_to(&mut self, tidx: usize) {
        let len = self.order.len().max(1);
        let cur = self.cursor % len;
        if self.order.get(cur) == Some(&tidx) {
            return;
        }
        if let Some(ahead) = (cur + 1..self.order.len()).find(|&k| self.order[k] == tidx) {
            self.order.remove(ahead);
        }
        let at = (cur + 1).min(self.order.len());
        self.order.insert(at, tidx);
        self.cursor = at;
    }

    /// `tidx` toca agora, no lugar da que estava na vez; a que estava na vez vem mais tarde.
    fn bring(&mut self, tidx: usize) -> bool {
        let len = self.order.len();
        if len == 0 {
            return false;
        }
        let cur = self.cursor % len;
        self.cursor = cur;
        match (cur..len).find(|&k| self.order[k] == tidx) {
            Some(k) => self.order.swap(cur, k),
            None => self.order.insert(cur, tidx),
        }
        true
    }
}

/// Calibrated master headroom matching GTA VI's native in-car radio bus (`World Wide FM` / `Flash FM`).
/// Combined with a smoother `powf(1.15)` perceptual curve so 70–85% sounds rich without a sudden spike at 100%,
/// while Dialogue Ducking drops playback gracefully whenever characters or NPCs speak.
const GTA_RADIO_MASTER_GAIN: f32 = 0.70;

static WHEEL_VOLUME_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3F80_0000);

/// Volume do carrossel (0..1) para a barra na tela.
pub fn wheel_volume() -> f32 {
    f32::from_bits(WHEEL_VOLUME_BITS.load(std::sync::atomic::Ordering::Relaxed))
}

fn publish_wheel_volume(v: f32) {
    WHEEL_VOLUME_BITS.store(v.to_bits(), std::sync::atomic::Ordering::Relaxed);
    crate::native_meta::set_wheel_volume(v);
}

/// Sink volume for a user volume `0..1`: smoother perceptual curve (`powf(1.15)`), steady
/// usable steps from 60% to 100%, scaled by the master headroom.
#[doc(hidden)]
pub fn effective_volume_for(volume: f32) -> f32 {
    let user_curve = volume.clamp(0.0, 1.0).powf(1.15);
    (user_curve * GTA_RADIO_MASTER_GAIN).clamp(0.0, 0.90)
}

/// Offline render through the exact in-game car-cabin chain (`SpatialSource` with no pan,
/// no muffle, duck 1.0, DJ fades on) followed by the sink volume for `user_volume`.
/// Returns interleaved stereo `f32` and the sample rate. Used by `examples/medir_loudness.rs`
/// to measure what the player actually hears — not part of the in-game path.
#[doc(hidden)]
pub fn render_offline_car(
    path: &std::path::Path,
    max_secs: f64,
    user_volume: f32,
    is_voice: bool,
) -> Result<(Vec<f32>, u32), String> {
    let voice_gain = if is_voice {
        measure_file_kms(path, 30.0).map(voice_static_gain)
    } else {
        None
    };
    let dec = crate::decode::open(path, 0)?;
    let dur = dec
        .total_duration()
        .map(|d| d.as_secs_f64())
        .unwrap_or(max_secs)
        .max(1.0);
    // Optional acoustic environment for measurements (e.g. nightclub): VW_MODE (0 car, 1 club,
    // 2 small speaker), VW_GAIN (duck/distance gain), VW_REVERB, VW_MUFFLE, VW_PAN.
    let envf = |k: &str, d: f32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let ctrl = Arc::new(SpatialControl::new());
    ctrl.set_full(
        envf("VW_PAN", 0.0),
        envf("VW_MUFFLE", 0.0),
        envf("VW_GAIN", 1.0),
        envf("VW_MODE", 0.0) as u8,
        envf("VW_REVERB", 0.0),
    );
    let src = SpatialSource::new(dec.convert_samples::<f32>(), ctrl, 0.0, dur, !is_voice)
        .with_static_gain(voice_gain);
    let sr = src.sample_rate();
    let vol = effective_volume_for(user_volume);
    let max_samples = (max_secs * sr as f64) as usize * 2;
    let out: Vec<f32> = src.take(max_samples).map(|s| s * vol).collect();
    Ok((out, sr))
}

/// Asymmetric gain envelope: faster smooth attack (`tau ~ 160 ms`) when ducking for voices/walls,
/// and lush cinema release (`tau ~ 650 ms`) when swelling back up after dialogue ends.
#[inline]
fn smooth_gain_step(cur: f32, target: f32, sample_rate: u32) -> f32 {
    let sr = sample_rate.max(8_000) as f32;
    let alpha = if target < cur {
        (1.0 / (0.16 * sr)).clamp(0.00005, 0.002)
    } else {
        (1.0 / (0.65 * sr)).clamp(0.00001, 0.0008)
    };
    (cur + alpha * (target - cur)).clamp(0.0, 1.25)
}

#[derive(Clone, Copy)]
struct ClubComb {
    buf: [f32; 2500],
    len: usize,
    pos: usize,
    lp: f32,
}

impl ClubComb {
    fn new(len: usize) -> Self {
        Self {
            buf: [0.0; 2500],
            len: len.clamp(1, 2500),
            pos: 0,
            lp: 0.0,
        }
    }

    #[inline]
    fn tick(&mut self, input: f32, feedback: f32, damp: f32) -> f32 {
        let out = self.buf[self.pos];
        self.lp += (1.0 - damp) * (out - self.lp);
        let next = (input + self.lp * feedback).clamp(-2.0, 2.0);
        self.buf[self.pos] = next;
        self.pos += 1;
        if self.pos >= self.len {
            self.pos = 0;
        }
        out
    }
}

/// Schroeder all-pass diffuser (Freeverb style): smears each comb echo into many reflections.
#[derive(Clone, Copy)]
struct ClubAllpass {
    buf: [f32; 640],
    len: usize,
    pos: usize,
}

impl ClubAllpass {
    fn new(len: usize) -> Self {
        Self {
            buf: [0.0; 640],
            len: len.clamp(1, 640),
            pos: 0,
        }
    }

    #[inline]
    fn tick(&mut self, input: f32) -> f32 {
        const G: f32 = 0.5;
        let delayed = self.buf[self.pos];
        let out = delayed - input;
        self.buf[self.pos] = (input + delayed * G).clamp(-4.0, 4.0);
        self.pos += 1;
        if self.pos >= self.len {
            self.pos = 0;
        }
        out
    }
}

/// Nightclub sub-bass extraction: 2-pole low-pass corner and mix amount.
const CLUB_SUB_HZ: f32 = 102.0;
const CLUB_SUB_MIX: f32 = 0.63;

/// Auto-DJ Club Mix timing parameters (2:50 hard cap + 8s Equal-Power Bass-Swap).
const CLUB_CROSSFADE_SECS: f64 = 8.0;
/// A partir daqui a pista pode trocar, mas so logo depois de um auge (nunca no meio dele, nem no
/// respiro que vem antes do drop).
const CLUB_SMART_WINDOW_START_SECS: f64 = 135.0;
/// Daqui em diante basta a musica nao estar no auge. Quase toda musica acaba antes disto.
const CLUB_LONG_SECS: f64 = 225.0;
/// Versao estendida que nunca sai do auge: troca de qualquer jeito, em cima da batida.
const CLUB_HARD_MIXOUT_START_SECS: f64 = 285.0;

const CLUB_COMB_TUNING: [f32; 4] = [1116.0, 1188.0, 1277.0, 1356.0];
const CLUB_ALLPASS_TUNING: [f32; 2] = [556.0, 441.0];
/// Freeverb stereo spread (samples @44.1 kHz) so L and R tails decorrelate (wide room).
const CLUB_STEREO_SPREAD: f32 = 23.0;
/// Comb feedback for RT60 ≈ 0.8 s (dense club hall with crystal-clear high-passed tail).
const CLUB_COMB_FEEDBACK: f32 = 0.78;
const CLUB_COMB_DAMP: f32 = 0.35;

/// Stereo nightclub room reverb: high-pass input (> 200 Hz so kick/sub stays tight & dry)
/// feeding 4 parallel damped combs + 2 series all-pass diffusers per side (Freeverb topology).
struct ClubReverb {
    combs_l: [ClubComb; 4],
    combs_r: [ClubComb; 4],
    ap_l: [ClubAllpass; 2],
    ap_r: [ClubAllpass; 2],
    hp_state: f32,
    hp_alpha: f32,
}

impl ClubReverb {
    fn new(sample_rate: u32) -> Box<Self> {
        let scale = (sample_rate.max(22_050) as f32 / 44_100.0).clamp(0.5, 1.15);
        let len = |n: f32| (n * scale) as usize;
        Box::new(Self {
            combs_l: CLUB_COMB_TUNING.map(|n| ClubComb::new(len(n))),
            combs_r: CLUB_COMB_TUNING.map(|n| ClubComb::new(len(n + CLUB_STEREO_SPREAD))),
            ap_l: CLUB_ALLPASS_TUNING.map(|n| ClubAllpass::new(len(n))),
            ap_r: CLUB_ALLPASS_TUNING.map(|n| ClubAllpass::new(len(n + CLUB_STEREO_SPREAD))),
            hp_state: 0.0,
            hp_alpha: one_pole_alpha(200.0, sample_rate),
        })
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        // High-pass mono feed so sub-bass stays dry and punchy while mids/vocals bloom across the hall.
        let mono = 0.5 * (l + r);
        self.hp_state += self.hp_alpha * (mono - self.hp_state);
        let input = (mono - self.hp_state) * 0.102;
        let mut wl = 0.0f32;
        let mut wr = 0.0f32;
        for c in &mut self.combs_l {
            wl += c.tick(input, CLUB_COMB_FEEDBACK, CLUB_COMB_DAMP);
        }
        for c in &mut self.combs_r {
            wr += c.tick(input, CLUB_COMB_FEEDBACK, CLUB_COMB_DAMP);
        }
        for a in &mut self.ap_l {
            wl = a.tick(wl);
        }
        for a in &mut self.ap_r {
            wr = a.tick(wr);
        }
        (wl, wr)
    }
}

const ROOM_COMB_TUNING: [f32; 4] = [521.0, 587.0, 653.0, 719.0];
const ROOM_ALLPASS_TUNING: [f32; 2] = [241.0, 193.0];
const ROOM_STEREO_SPREAD: f32 = 17.0;
const ROOM_COMB_FEEDBACK: f32 = 0.62;
const ROOM_COMB_DAMP: f32 = 0.48;

/// Short architectural stereo room reverb (RT60 ~0.35 s) for bars, lounges, shops,
/// indoor table speakers, and tight closed car cabins — kept completely separate from `ClubReverb`.
struct RoomReverb {
    combs_l: [ClubComb; 4],
    combs_r: [ClubComb; 4],
    ap_l: [ClubAllpass; 2],
    ap_r: [ClubAllpass; 2],
    hp_state: f32,
    hp_alpha: f32,
}

impl RoomReverb {
    fn new(sample_rate: u32) -> Box<Self> {
        let scale = (sample_rate.max(22_050) as f32 / 44_100.0).clamp(0.5, 1.15);
        let len = |n: f32| (n * scale) as usize;
        Box::new(Self {
            combs_l: ROOM_COMB_TUNING.map(|n| ClubComb::new(len(n))),
            combs_r: ROOM_COMB_TUNING.map(|n| ClubComb::new(len(n + ROOM_STEREO_SPREAD))),
            ap_l: ROOM_ALLPASS_TUNING.map(|n| ClubAllpass::new(len(n))),
            ap_r: ROOM_ALLPASS_TUNING.map(|n| ClubAllpass::new(len(n + ROOM_STEREO_SPREAD))),
            hp_state: 0.0,
            hp_alpha: one_pole_alpha(240.0, sample_rate),
        })
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let mono = 0.5 * (l + r);
        self.hp_state += self.hp_alpha * (mono - self.hp_state);
        let input = (mono - self.hp_state) * 0.115;
        let mut wl = 0.0f32;
        let mut wr = 0.0f32;
        for c in &mut self.combs_l {
            wl += c.tick(input, ROOM_COMB_FEEDBACK, ROOM_COMB_DAMP);
        }
        for c in &mut self.combs_r {
            wr += c.tick(input, ROOM_COMB_FEEDBACK, ROOM_COMB_DAMP);
        }
        for a in &mut self.ap_l {
            wl = a.tick(wl);
        }
        for a in &mut self.ap_r {
            wr = a.tick(wr);
        }
        (wl, wr)
    }
}

/// Scans up to `max_scan_secs` of an audio source in 20 ms windows to find the first
/// sustained audible audio (`rms >= 0.012` for 40 ms). Returns `0.0` for normal tracks
/// starting before 1.4 s, or `(audible_secs - 0.20)` so long dead/fade-in intros are skipped.
fn detect_leading_silence_in_source<S: Source<Item = f32>>(mut src: S, max_scan_secs: f64) -> f64 {
    let channels = src.channels().max(1) as usize;
    let sr = src.sample_rate().max(8_000) as usize;
    let win_frames = (sr / 50).max(1);
    let max_frames = ((max_scan_secs * sr as f64) as usize).max(win_frames * 2);

    let mut frame_idx = 0usize;
    let mut win_idx = 0usize;
    let mut win_frames_acc = 0usize;
    let mut sq_sum = 0.0f64;
    let mut consec_audible = 0u32;
    let mut first_win_idx = 0usize;

    while frame_idx < max_frames {
        let mut frame_sq = 0.0f64;
        for c in 0..channels {
            let Some(sample) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| src.next()))
                .ok()
                .flatten()
            else {
                return if c == 0 && frame_idx >= max_frames {
                    (max_scan_secs - 0.5).max(0.0)
                } else {
                    0.0
                };
            };
            let s = if sample.is_finite() { sample as f64 } else { 0.0 };
            frame_sq += s * s;
        }
        sq_sum += frame_sq / channels as f64;
        frame_idx += 1;
        win_frames_acc += 1;

        if win_frames_acc >= win_frames {
            let rms = (sq_sum / win_frames_acc as f64).sqrt();
            if rms >= 0.012 {
                if consec_audible == 0 {
                    first_win_idx = win_idx;
                }
                consec_audible += 1;
                if consec_audible >= 2 {
                    let audible_secs = (first_win_idx * win_frames) as f64 / sr as f64;
                    return if audible_secs < 1.4 {
                        0.0
                    } else {
                        (audible_secs - 0.20).max(0.0)
                    };
                }
            } else {
                consec_audible = 0;
            }
            win_idx += 1;
            win_frames_acc = 0;
            sq_sum = 0.0;
        }
    }
    (max_scan_secs - 0.5).max(0.0)
}

fn detect_leading_silence_secs(path: &Path) -> f64 {
    let Ok(decoder) = EngineState::open_decoder_safe(path) else {
        return 0.0;
    };
    detect_leading_silence_in_source(decoder.convert_samples::<f32>(), 16.0)
}

/// Scans up to the first 34 s of a long club track (>= 4:00) in 0.5 s RMS windows to skip
/// dead clip intros or sparse dry-kick Extended Mix intros so the song enters with groove.
fn detect_club_cue_in_in_source<S: Source<Item = f32>>(mut src: S, duration_secs: f64) -> f64 {
    if duration_secs < 240.0 {
        return 0.0;
    }
    let sr = src.sample_rate().max(8_000) as usize;
    let channels = src.channels().max(1) as usize;
    let win_frames = (sr / 2).max(1);
    const MAX_WINS: usize = 68; // 34.0 s @ 0.5 s/window

    let mut wins: Vec<f64> = Vec::with_capacity(MAX_WINS);
    for _ in 0..MAX_WINS {
        let mut sq_sum = 0.0f64;
        let mut frames = 0usize;
        for _ in 0..win_frames {
            let mut frame_sq = 0.0f64;
            let mut got_any = false;
            for _ in 0..channels {
                if let Some(sample) = src.next() {
                    got_any = true;
                    let s = if sample.is_finite() { sample as f64 } else { 0.0 };
                    frame_sq += s * s;
                }
            }
            if !got_any {
                break;
            }
            sq_sum += frame_sq / channels as f64;
            frames += 1;
        }
        if frames < win_frames / 2 {
            break;
        }
        wins.push((sq_sum / frames as f64).sqrt());
    }

    if wins.len() < 24 {
        return 0.0;
    }
    let mut ref_pool: Vec<f64> = wins[20..].to_vec(); // 10.0s .. 34.0s
    ref_pool.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p85_idx = ((ref_pool.len() - 1) * 85) / 100;
    let ref_rms = ref_pool[p85_idx];
    if ref_rms < 0.02 {
        return 0.0;
    }

    let threshold = 0.58 * ref_rms;
    let search_end = wins.len().saturating_sub(1).min(56); // up to 28.0s
    for i in 0..search_end {
        if wins[i] >= threshold && wins[i + 1] >= threshold {
            let cue = (i as f64 * 0.5 - 0.5).max(0.0);
            return if cue < 3.0 || cue >= duration_secs - 30.0 {
                0.0
            } else {
                cue
            };
        }
    }
    0.0
}

fn detect_club_cue_in_secs(path: &Path, duration_secs: f64) -> f64 {
    if duration_secs < 240.0 {
        return 0.0;
    }
    let Ok(decoder) = EngineState::open_decoder_safe(path) else {
        return 0.0;
    };
    detect_club_cue_in_in_source(decoder.convert_samples::<f32>(), duration_secs)
}

/// Zero-click real-time stereo spatializer, broadcast loudness normalizer (AGC + soft limiter),
/// dead-silence tail trimmer, Nightclub PA sub-bass/reverb DSP, and wall low-pass filter (`muffle`).
/// O carro no som: alto-falante solto (carro amassado) e vento de moto ou capota aberta. Tudo entra
/// e sai aos poucos, e parado em zero o som passa sem ser tocado.
#[derive(Default)]
struct CarWear {
    want_rattle: f32,
    want_wind: f32,
    rattle: f32,
    wind: f32,
    bass: f32,
    env: f32,
    buzz_lp: f32,
    gust: f32,
    gust_to: f32,
    lp_l: f32,
    lp_r: f32,
    n: u32,
    rng: u32,
}

impl CarWear {
    fn busy(&self) -> bool {
        self.want_rattle > 0.0 || self.want_wind > 0.0 || self.rattle > 0.0 || self.wind > 0.0
    }

    fn tick(&mut self, l: f32, r: f32, sr: f32) -> (f32, f32) {
        let glide = (1.0 / (0.45 * sr)).min(0.1);
        self.rattle += glide * (self.want_rattle - self.rattle);
        self.wind += glide * (self.want_wind - self.wind);
        if self.want_rattle == 0.0 && self.rattle < 0.0005 {
            self.rattle = 0.0;
        }
        if self.want_wind == 0.0 && self.wind < 0.0005 {
            self.wind = 0.0;
        }
        // Vento em rajadas: um alvo novo a cada 0,4 s, alcancado devagar.
        if self.n == 0 {
            self.n = (0.4 * sr) as u32;
            let mut s = self.rng.max(1);
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            self.rng = s;
            self.gust_to = (s & 0xFFFF) as f32 / 65_535.0;
        }
        self.n -= 1;
        self.gust += (1.0 / (0.5 * sr)).min(0.1) * (self.gust_to - self.gust);
        let a_hi = (1.0 - (-core::f32::consts::TAU * 2_600.0 / sr).exp()).clamp(0.0, 1.0);
        self.lp_l += a_hi * (l - self.lp_l);
        self.lp_r += a_hi * (r - self.lp_r);
        // O vento come primeiro o agudo e depois um pouco do volume.
        let eat = self.wind * (0.30 + 0.35 * self.gust);
        let gain = 1.0 - self.wind * (0.10 + 0.14 * self.gust);
        let mut out_l = (l + (self.lp_l - l) * eat) * gain;
        let mut out_r = (r + (self.lp_r - r) * eat) * gain;
        // Alto-falante solto: treme junto com o grave, e so quando tem grave.
        let a_lo = (1.0 - (-core::f32::consts::TAU * 130.0 / sr).exp()).clamp(0.0, 1.0);
        self.bass += a_lo * (0.5 * (l + r) - self.bass);
        let hit = self.bass.abs();
        self.env += if hit > self.env { 0.01 } else { 0.0006 } * (hit - self.env);
        if self.rattle > 0.0 {
            let square = (self.bass * 40.0).clamp(-1.0, 1.0);
            let a_bz = (1.0 - (-core::f32::consts::TAU * 420.0 / sr).exp()).clamp(0.0, 1.0);
            self.buzz_lp += a_bz * (square - self.buzz_lp);
            let buzz = (square - self.buzz_lp) * (self.env * 0.55).min(0.09) * self.rattle;
            let dull = 1.0 - 0.10 * self.rattle;
            out_l = out_l * dull + buzz;
            out_r = out_r * dull + buzz * 0.55; // um lado treme mais que o outro
        }
        (soft_limit(out_l), soft_limit(out_r))
    }
}

/// Os coeficientes dos filtros. Cada um custa uma exponencial, e antes varios eram refeitos a cada
/// amostra (ate 48 mil vezes por segundo) com o mesmo resultado.
struct Coefs {
    rate: u32,
    hp: (f32, f32),
    hf: (f32, f32),
    c700: f32,
    c900: f32,
    c1100: f32,
    c1200: f32,
    c1400: f32,
    c3600: f32,
    c4500: f32,
    c5200: f32,
    c6500: f32,
    csub: f32,
}

impl Coefs {
    fn new(rate: u32) -> Self {
        let c = |hz: f32| one_pole_alpha(hz, rate);
        Self {
            rate,
            hp: (-1.0, 0.0),
            hf: (-1.0, 0.0),
            c700: c(700.0),
            c900: c(900.0),
            c1100: c(1_100.0),
            c1200: c(1_200.0),
            c1400: c(1_400.0),
            c3600: c(3_600.0),
            c4500: c(4_500.0),
            c5200: c(5_200.0),
            c6500: c(6_500.0),
            csub: c(CLUB_SUB_HZ),
        }
    }

    #[inline]
    fn hp(&mut self, hz: f32) -> f32 {
        if self.hp.0 != hz {
            let sr = self.rate.max(8_000) as f32;
            self.hp = (hz, (1.0 - (-core::f32::consts::TAU * hz / sr).exp()).clamp(0.001, 0.25));
        }
        self.hp.1
    }

    #[inline]
    fn hf(&mut self, hz: f32) -> f32 {
        if self.hf.0 != hz {
            self.hf = (hz, one_pole_alpha(hz, self.rate));
        }
        self.hf.1
    }
}

struct SpatialSource<S> {
    coef: Coefs,
    /// Entrada da musica desde o comeco (s). Curta quando o jogador apertou "proxima".
    fade_in_secs: f64,
    inner: S,
    in_channels: u16,
    out_channels: u16,
    sample_rate: u32,
    ctrl: Arc<SpatialControl>,
    start_offset_secs: f64,
    duration_secs: f64,
    smooth_fade: bool,
    frames_played: u64,
    smooth_pan: f32,
    smooth_muffle: f32,
    smooth_gain: f32,
    smooth_reverb: f32,
    lp_l: f32,
    lp2_l: f32,
    lp2_r: f32,
    lp_r: f32,
    alpha_l: f32,
    alpha_r: f32,
    hp_l: f32,
    hp_r: f32,
    hp2_l: f32,
    hp2_r: f32,
    fm_l: f32,
    fm_r: f32,
    spk_mid_l: f32,
    spk_mid_r: f32,
    sub_l: f32,
    sub_r: f32,
    sub1_l: f32,
    sub1_r: f32,
    club_air_l: f32,
    club_air_r: f32,
    rms_sq: f32,
    norm_gain: f32,
    /// K-weighting filters for the loudness detector (stage 1 shelf, stage 2 high-pass) per side.
    kw_l: [Biquad; 2],
    kw_r: [Biquad; 2],
    /// Pre-measured static gain (short voice clips): AGC frozen at this value.
    static_gain: bool,
    silent_frames: u32,
    tail_env: f32,
    tail_fade_frames: u32,
    club_reverb: Option<Box<ClubReverb>>,
    room_reverb: Option<Box<RoomReverb>>,
    eq0_l: Biquad,
    eq0_r: Biquad,
    eq1_l: Biquad,
    eq1_r: Biquad,
    last_eq_cfg: (u16, i32, i32, u16, i32, i32),
    shell: CarShell,
    smooth_fm_static: f32,
    fm_rng: u32,
    crash_seen: u32,
    crash_left: u32,
    crash_total: u32,
    crash_force: f32,
    crash_env: f32,
    crash_gate: f32,
    zap_seen: u32,
    zap_left: u32,
    zap_amp: f32,
    zap_hp: f32,
    wear: CarWear,
    fm_hp: f32,
    fm_lp: f32,
    pending_right: Option<f32>,
    sidechain_ctrl: Option<Arc<SpatialControl>>,
    out_voice_env: f32,
    smooth_vocal_pocket: f32,
    smooth_pause_swell: f32,
    vp_lo_l: f32,
    vp_lo_r: f32,
    vp_hi_l: f32,
    vp_hi_r: f32,
    dj_hp1_l: f32,
    dj_hp1_r: f32,
    dj_hp2_l: f32,
    dj_hp2_r: f32,
    short_rms_sq: f32,
    body_rms_sq: f32,
    dip_frames: u32,
    beat_fast_sub: f32,
    beat_slow_sub: f32,
    beat_air_env: f32,
    beat_pulse: f32,
    beat_decim: u16,
    feel: Feel,
    beat_was_club: bool,
}

impl<S: Source<Item = f32>> SpatialSource<S> {
    fn new(
        inner: S,
        ctrl: Arc<SpatialControl>,
        start_offset_secs: f64,
        duration_secs: f64,
        smooth_fade: bool,
    ) -> Self {
        let in_ch = inner.channels().max(1);
        // Output is always stereo: mono is widened, multichannel is folded down (ITU).
        let out_ch = 2;
        let sr = inner.sample_rate();
        let (p0, m0, g0, _mode0, rev0) = ctrl.load_full();
        ctrl.set_pos(start_offset_secs);
        ctrl.set_local_pos(0.0);
        ctrl.set_energy_dip_ready(false);
        let crash_seen = ctrl.load_crash(); // batida antiga nao chia na musica nova
        let zap_seen = ctrl.zap_bits.load(Ordering::Relaxed);
        Self {
            coef: Coefs::new(sr),
            fade_in_secs: 1.10,
            inner,
            in_channels: in_ch,
            out_channels: out_ch,
            sample_rate: sr,
            ctrl,
            start_offset_secs,
            duration_secs,
            smooth_fade,
            frames_played: 0,
            smooth_pan: p0,
            smooth_muffle: m0,
            smooth_gain: g0,
            smooth_reverb: rev0,
            lp_l: 0.0,
            lp2_l: 0.0,
            lp2_r: 0.0,
            lp_r: 0.0,
            alpha_l: 1.0,
            alpha_r: 1.0,
            hp_l: 0.0,
            hp_r: 0.0,
            hp2_l: 0.0,
            hp2_r: 0.0,
            fm_l: 0.0,
            fm_r: 0.0,
            spk_mid_l: 0.0,
            spk_mid_r: 0.0,
            sub_l: 0.0,
            sub_r: 0.0,
            sub1_l: 0.0,
            sub1_r: 0.0,
            club_air_l: 0.0,
            club_air_r: 0.0,
            rms_sq: AGC_TARGET_KMS,
            norm_gain: 0.88,
            kw_l: [Biquad::k_shelf(sr), Biquad::k_highpass(sr)],
            kw_r: [Biquad::k_shelf(sr), Biquad::k_highpass(sr)],
            static_gain: false,
            silent_frames: 0,
            tail_env: 0.15,
            tail_fade_frames: 0,
            club_reverb: None,
            room_reverb: None,
            eq0_l: Biquad::identity(),
            eq0_r: Biquad::identity(),
            eq1_l: Biquad::identity(),
            eq1_r: Biquad::identity(),
            last_eq_cfg: (0, 0, 100, 0, 0, 100),
            shell: CarShell::default(),
            smooth_fm_static: 0.0,
            fm_rng: 0xA51F_91D3,
            crash_seen,
            crash_left: 0,
            crash_total: 1,
            crash_force: 0.0,
            crash_env: 0.0,
            crash_gate: 0.0,
            zap_seen,
            zap_left: 0,
            zap_amp: 0.0,
            zap_hp: 0.0,
            wear: CarWear::default(),
            fm_hp: 0.0,
            fm_lp: 0.0,
            pending_right: None,
            sidechain_ctrl: None,
            out_voice_env: 0.0,
            smooth_vocal_pocket: 0.0,
            smooth_pause_swell: 1.0,
            vp_lo_l: 0.0,
            vp_lo_r: 0.0,
            vp_hi_l: 0.0,
            vp_hi_r: 0.0,
            dj_hp1_l: 0.0,
            dj_hp1_r: 0.0,
            dj_hp2_l: 0.0,
            dj_hp2_r: 0.0,
            short_rms_sq: AGC_TARGET_KMS,
            body_rms_sq: AGC_TARGET_KMS,
            dip_frames: 0,
            beat_fast_sub: 0.0,
            beat_slow_sub: 0.0,
            beat_air_env: 0.0,
            beat_pulse: 0.0,
            beat_decim: 0,
            feel: Feel::default(),
            beat_was_club: false,
        }
    }
}

impl<S> Drop for SpatialSource<S> {
    fn drop(&mut self) {
        if self.beat_was_club {
            reset_live_beat();
        }
    }
}

#[inline]
fn smoothstep01(x: f32) -> f32 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Direct-form-I biquad (used for the ITU-R BS.1770 K-weighting of the loudness detector).
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = if y.is_finite() { y } else { 0.0 };
        self.y1
    }

    /// BS.1770-4 stage 1: high-shelf (+4 dB above ~1.7 kHz, head acoustic model).
    fn k_shelf(sample_rate: u32) -> Self {
        let fs = sample_rate.max(8_000) as f64;
        let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
        let k = (std::f64::consts::PI * f0 / fs).tan();
        let vh = 10f64.powf(g / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        Self {
            b0: ((vh + vb * k / q + k * k) / a0) as f32,
            b1: (2.0 * (k * k - vh) / a0) as f32,
            b2: ((vh - vb * k / q + k * k) / a0) as f32,
            a1: (2.0 * (k * k - 1.0) / a0) as f32,
            a2: ((1.0 - k / q + k * k) / a0) as f32,
            ..Default::default()
        }
    }

    /// BS.1770-4 stage 2: RLB high-pass (~38 Hz).
    fn k_highpass(sample_rate: u32) -> Self {
        let fs = sample_rate.max(8_000) as f64;
        let (f0, q) = (38.13547087602444, 0.5003270373238773);
        let k = (std::f64::consts::PI * f0 / fs).tan();
        let a0 = 1.0 + k / q + k * k;
        Self {
            b0: 1.0,
            b1: -2.0,
            b2: 1.0,
            a1: (2.0 * (k * k - 1.0) / a0) as f32,
            a2: ((1.0 - k / q + k * k) / a0) as f32,
            ..Default::default()
        }
    }

    fn identity() -> Self {
        Self {
            b0: 1.0,
            ..Default::default()
        }
    }

    /// Corte de dois polos (12 dB por oitava), o mesmo tipo que o jogo usa na voz. 0 Hz = nao corta.
    fn cut(sample_rate: u32, freq_hz: f32, q: f32, low_pass: bool) -> Self {
        let fs = sample_rate.max(8_000) as f64;
        if !freq_hz.is_finite() || freq_hz < 20.0 || f64::from(freq_hz) > fs * 0.45 {
            return Self::identity();
        }
        let q = if q.is_finite() && q >= 0.07 { f64::from(q.min(10.0)) } else { std::f64::consts::FRAC_1_SQRT_2 };
        let w0 = std::f64::consts::TAU * f64::from(freq_hz) / fs;
        let (alpha, c) = (w0.sin() / (2.0 * q), w0.cos());
        let a0 = 1.0 + alpha;
        let (edge, mid) = if low_pass { ((1.0 - c) / 2.0, 1.0 - c) } else { ((1.0 + c) / 2.0, -(1.0 + c)) };
        Self {
            b0: (edge / a0) as f32,
            b1: (mid / a0) as f32,
            b2: (edge / a0) as f32,
            a1: ((-2.0 * c) / a0) as f32,
            a2: ((1.0 - alpha) / a0) as f32,
            ..Default::default()
        }
    }

    /// Troca so os numeros do filtro e guarda o que ele ja vinha tocando (sem estalo).
    fn retune(&mut self, to: Self) {
        (self.b0, self.b1, self.b2, self.a1, self.a2) = (to.b0, to.b1, to.b2, to.a1, to.a2);
    }

    /// RBJ Audio EQ Cookbook peaking parametric EQ band (mirrors RAGE voice `+0x35C..+0x37B`).
    fn peaking(sample_rate: u32, freq_hz: f32, q: f32, gain_db: f32) -> Self {
        let fs = sample_rate.max(8_000) as f64;
        if !freq_hz.is_finite()
            || !q.is_finite()
            || !gain_db.is_finite()
            || gain_db.abs() < 0.25
            || freq_hz < 30.0
            || freq_hz > (fs as f32) * 0.45
        {
            return Self::identity();
        }
        let a = 10.0f64.powf((gain_db.clamp(-18.0, 12.0) as f64) / 40.0);
        let w0 = std::f64::consts::TAU * (freq_hz as f64) / fs;
        let alpha = w0.sin() / (2.0 * (q.clamp(0.25, 10.0) as f64));
        let cos_w0 = w0.cos();
        let a0 = 1.0 + alpha / a;
        Self {
            b0: ((1.0 + alpha * a) / a0) as f32,
            b1: ((-2.0 * cos_w0) / a0) as f32,
            b2: ((1.0 - alpha * a) / a0) as f32,
            a1: ((-2.0 * cos_w0) / a0) as f32,
            a2: ((1.0 - alpha / a) / a0) as f32,
            ..Default::default()
        }
    }
}

/// K-weighted short-term loudness target for the broadcast AGC (mean-square of the K-weighted
/// signal, i.e. what LUFS measures). Calibrated so the average music output matches v0.4.1.
const AGC_TARGET_KMS: f32 = 0.0953;
/// Below this K-weighted mean-square (≈ -40 LUFS-ish before gain) the AGC freezes instead of
/// pumping quiet intros / fade-outs / room tone up.
const AGC_GATE_KMS: f32 = 0.000_10;
const AGC_MIN_GAIN: f32 = 0.30;
/// +7.6 dB: enough for very dynamic masters (e.g. -24 LUFS ballads) to sit with the rest.
const AGC_MAX_GAIN: f32 = 2.40;

/// DJ voice / vinheta level relative to the music (dB). 0 = same loudness (EBU R128 practice);
/// +1 dB keeps the announcer intelligible over car-cabin noise without sounding "stuck on top".
const VOICE_BIAS_DB: f32 = 1.0;

/// Where music actually settles relative to the AGC's nominal target. The detector attacks
/// fast and releases slowly (peak-leaning), so music integrates ~5.1 LU *below* the target.
/// Measured with `examples/medir_loudness.rs` over 33 tracks of all 11 stations
/// (output -22.0 LUFS vs nominal -16.9 LUFS at volume 100%). Re-measure if the AGC changes.
const AGC_EQUILIBRIUM_OFFSET_DB: f32 = -5.1;

/// ITU-R BS.1770-4 gated integrated loudness of the first `max_secs` of a file, returned as the
/// gated mean-square of the K-weighted signal (sum over channels). `None` if undecodable/silent.
fn integrated_kms(samples: impl Iterator<Item = f32>, channels: u16, sample_rate: u32) -> Option<f32> {
    let ch = channels.max(1) as usize;
    let mut filters: Vec<[Biquad; 2]> = (0..ch.min(2))
        .map(|_| [Biquad::k_shelf(sample_rate), Biquad::k_highpass(sample_rate)])
        .collect();
    let last_filter = filters.len() - 1;
    // 400 ms blocks with 75% overlap -> 100 ms hop.
    let hop = (sample_rate as usize / 10).max(1);
    let mut hop_energy: Vec<f64> = Vec::new();
    let (mut acc, mut n, mut c) = (0.0f64, 0usize, 0usize);
    for s in samples {
        if c < 2 {
            let f = &mut filters[c.min(last_filter)];
            let s1 = f[0].tick(s);
            let y = f[1].tick(s1);
            acc += (y as f64) * (y as f64);
        }
        c += 1;
        if c == ch {
            c = 0;
            n += 1;
            if n == hop {
                hop_energy.push(acc / hop as f64);
                acc = 0.0;
                n = 0;
            }
        }
    }
    if ch == 1 {
        // Mono is reproduced on both speakers: BS.1770 counts it once per channel.
        for e in &mut hop_energy {
            *e *= 2.0;
        }
    }
    let blocks: Vec<f64> = hop_energy.windows(4).map(|w| w.iter().sum::<f64>() / 4.0).collect();
    let lufs = |ms: f64| -0.691 + 10.0 * ms.max(1e-12).log10();
    let abs_gated: Vec<f64> = blocks.into_iter().filter(|&ms| lufs(ms) > -70.0).collect();
    if abs_gated.is_empty() {
        return None;
    }
    let mean_abs = abs_gated.iter().sum::<f64>() / abs_gated.len() as f64;
    let rel_gate = lufs(mean_abs) - 10.0;
    let rel: Vec<f64> = abs_gated.into_iter().filter(|&ms| lufs(ms) > rel_gate).collect();
    if rel.is_empty() {
        return None;
    }
    Some((rel.iter().sum::<f64>() / rel.len() as f64) as f32)
}

/// Static gain that puts a short clip (vinheta / DJ voice) at the music loudness target
/// plus [`VOICE_BIAS_DB`]. Short clips can't use the slow AGC: it never reaches its target.
fn voice_static_gain(kms: f32) -> f32 {
    let bias = 10f32.powf((VOICE_BIAS_DB + AGC_EQUILIBRIUM_OFFSET_DB) / 20.0);
    ((AGC_TARGET_KMS / kms.max(1e-9)).sqrt() * bias).clamp(AGC_MIN_GAIN, AGC_MAX_GAIN)
}

fn measure_file_kms(path: &std::path::Path, max_secs: f64) -> Option<f32> {
    let dec = crate::decode::open(path, 0).ok()?;
    let (ch, sr) = (dec.channels(), dec.sample_rate());
    let max = (max_secs * sr as f64) as usize * ch as usize;
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        integrated_kms(dec.convert_samples::<f32>().take(max), ch, sr)
    }))
    .ok()
    .flatten()
}

/// Soft-knee peak limiter: bit-transparent below `LIMITER_KNEE`, smooth `tanh` shoulder above,
/// never exceeds `1.0`. Replaces the former always-on `tanh` (which colored every sample:
/// `tanh(0.5) = 0.46`) and the hard `clamp(±0.99)` (which clipped squarely when duck gain > 1).
const LIMITER_KNEE: f32 = 0.80;

#[inline]
fn soft_limit(x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    let a = x.abs();
    if a <= LIMITER_KNEE {
        return x;
    }
    let head = 1.0 - LIMITER_KNEE;
    let y = LIMITER_KNEE + head * ((a - LIMITER_KNEE) / head).tanh();
    y.copysign(x)
}

/// One-pole low-pass coefficient for a cutoff in Hz at the source's own sample rate
/// (so 44.1 kHz and 48 kHz files get the same tone).
#[inline]
fn one_pole_alpha(fc_hz: f32, sample_rate: u32) -> f32 {
    let sr = sample_rate.max(8_000) as f32;
    (1.0 - (-core::f32::consts::TAU * fc_hz / sr).exp()).clamp(0.01, 1.0)
}

/// ITU-R BS.775 style fold-down of a multichannel frame to stereo (LFE dropped, centre and
/// surrounds at -3 dB), normalised so a full-scale centre-only signal stays ≤ 1.0.
/// Assumes the WAVE/Symphonia channel order: FL FR FC LFE BL BR SL SR.
fn downmix_to_stereo(frame: &[f32]) -> (f32, f32) {
    const M3: f32 = core::f32::consts::FRAC_1_SQRT_2;
    let g = |i: usize| frame.get(i).copied().unwrap_or(0.0);
    let (l, r, norm) = match frame.len() {
        0 => return (0.0, 0.0),
        1 => return (g(0), g(0)),
        2 => return (g(0), g(1)),
        // L R C
        3 => (g(0) + M3 * g(2), g(1) + M3 * g(2), 1.0 + M3),
        // quad: FL FR BL BR
        4 => (g(0) + M3 * g(2), g(1) + M3 * g(3), 1.0 + M3),
        // 5.0: FL FR FC BL BR
        5 => (
            g(0) + M3 * g(2) + M3 * g(3),
            g(1) + M3 * g(2) + M3 * g(4),
            1.0 + 2.0 * M3,
        ),
        // 5.1: FL FR FC LFE BL BR
        6 => (
            g(0) + M3 * g(2) + M3 * g(4),
            g(1) + M3 * g(2) + M3 * g(5),
            1.0 + 2.0 * M3,
        ),
        // 6.1: FL FR FC LFE BC SL SR
        7 => (
            g(0) + M3 * g(2) + 0.5 * g(4) + M3 * g(5),
            g(1) + M3 * g(2) + 0.5 * g(4) + M3 * g(6),
            1.0 + 2.0 * M3 + 0.5,
        ),
        // 7.1 and wider: FL FR FC LFE BL BR SL SR (extra channels ignored)
        _ => (
            g(0) + M3 * g(2) + M3 * g(4) + M3 * g(6),
            g(1) + M3 * g(2) + M3 * g(5) + M3 * g(7),
            1.0 + 3.0 * M3,
        ),
    };
    (l / norm, r / norm)
}

/// Balanced binaural stereo panning for 3D world audio sources.
/// Preserves perceived total loudness when turning the camera and keeps a natural
/// floor on the far ear (real-world diffraction/reflections) so one side never drops
/// to near-silence while the other spikes.
#[inline]
fn balanced_spatial_pan_gains(pan: f32, target_mode: u8) -> (f32, f32) {
    let depth = match target_mode {
        1 => 0.26,
        3 => 0.30,
        _ => 0.38,
    };
    let eff = pan.clamp(-1.0, 1.0) * depth;
    let angle = (eff + 1.0) * core::f32::consts::FRAC_PI_4;
    let norm = 1.0 / (1.0 + 0.16 * eff.abs());
    let gain_l = angle.cos() * core::f32::consts::SQRT_2 * norm;
    let gain_r = angle.sin() * core::f32::consts::SQRT_2 * norm;
    (gain_l, gain_r)
}

#[inline]
fn muffle_to_lpf_alpha(muf: f32, sample_rate: u32) -> f32 {
    let m = muf.clamp(0.0, 0.95);
    // Logarithmic cutoff mapping: 18,000 Hz (m=0) -> 380 Hz (m=1)
    let fc = 18_000.0 * (-3.857_95_f32 * m).exp();
    let sr = sample_rate.max(8_000) as f32;
    (1.0 - (-core::f32::consts::TAU * fc / sr).exp()).clamp(0.02, 1.0)
}

impl<S: Source<Item = f32>> SpatialSource<S> {
    /// Freezes the loudness normalizer at a pre-measured gain (see [`voice_static_gain`]).
    fn with_static_gain(mut self, gain: Option<f32>) -> Self {
        if let Some(g) = gain.filter(|g| g.is_finite() && *g > 0.0) {
            self.norm_gain = g;
            self.static_gain = true;
        }
        self
    }

    /// Links a music deck to the DJ vinheta channel for real-time Broadcast FM v2
    /// Vocal-Pocket EQ (`900–3600 Hz`) and organic breath-swell during radialista pauses.
    fn with_sidechain(mut self, ctrl: Arc<SpatialControl>) -> Self {
        self.sidechain_ctrl = Some(ctrl);
        self
    }

    #[inline]
    fn next_inner_sample(&mut self) -> Option<f32> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.inner.next()))
            .ok()
            .flatten()
    }
}

/// O carro como filtro, para quem ouve da rua (modo 6): os cortes que o jogo aplica na voz dele.
struct CarShell {
    hz: [f32; 2],
    cut: [[Biquad; 2]; 2],
    set: [i32; 4],
}

impl Default for CarShell {
    fn default() -> Self {
        Self { hz: [20_000.0, 10.0], cut: [[Biquad::identity(); 2]; 2], set: [0; 4] }
    }
}

impl<S: Source<Item = f32>> SpatialSource<S> {
    /// Agudo e grave cortados como o jogo corta, e o som vira um ponto so (a voz do carro e mono).
    #[inline]
    fn car_shell(&mut self, l: f32, r: f32, lpf: u32, hpf: u32) -> (f32, f32) {
        if self.frames_played & 63 == 0 {
            // A porta abrindo anda por oitavas, suave, em vez de pular.
            let want = [if lpf >= 60 { lpf as f32 } else { 20_000.0 }, if hpf >= 20 { hpf as f32 } else { 10.0 }];
            let step = (64.0 / (0.05 * self.sample_rate.max(8_000) as f32)).min(1.0);
            for (h, w) in self.shell.hz.iter_mut().zip(want) {
                *h *= (w / *h).powf(step);
            }
            let (lq, hq) = self.ctrl.load_native_q();
            let [lp, hp] = self.shell.hz;
            let set = [(lp.log2() * 48.0) as i32, (hp.log2() * 48.0) as i32, (lq * 50.0) as i32, (hq * 50.0) as i32];
            if set != self.shell.set {
                self.shell.set = set;
                let low = Biquad::cut(self.sample_rate, if lp < 19_000.0 { lp } else { 0.0 }, lq, true);
                let high = Biquad::cut(self.sample_rate, hp, hq, false);
                for side in &mut self.shell.cut {
                    side[0].retune(low);
                    side[1].retune(high);
                }
            }
        }
        let m = 0.5 * (l + r);
        let (l, r) = (l * 0.15 + m * 0.85, r * 0.15 + m * 0.85);
        let [cl, cr] = &mut self.shell.cut;
        let (l, r) = (cl[0].tick(l), cr[0].tick(r));
        (cl[1].tick(l), cr[1].tick(r))
    }
}

impl<S: Source<Item = f32>> Iterator for SpatialSource<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(r) = self.pending_right.take() {
            return Some(r);
        }

        let local_secs = self.frames_played as f64 / self.sample_rate.max(1) as f64;
        let cur_pos = self.start_offset_secs + local_secs;

        // Smooth DJ Fade-In & End-of-Track Fade-Out (prevents abrupt cuts and trims dead MP3 tails!)
        let is_club_pa = self.ctrl.load_full().3 == 1;
        let dj_mix_in_len = self.ctrl.load_dj_mix_in() as f64;
        let (forced_start, forced_len) = self.ctrl.load_forced_fade_out();
        let mut dj_hpf_hz: f32 = 0.0;
        let mut dj_sub_scale: f32 = 1.0;

        let mut fade_gain = if self.smooth_fade && dj_mix_in_len > 0.5 && local_secs < dj_mix_in_len {
            let t = (local_secs / dj_mix_in_len).clamp(0.0, 1.0) as f32;
            let swap_in = smoothstep01((t - 0.42) / 0.16);
            dj_hpf_hz = dj_hpf_hz.max(280.0 * (1.0 - swap_in));
            dj_sub_scale *= swap_in;
            (t * core::f32::consts::FRAC_PI_2).sin().clamp(0.0, 1.0)
        } else if self.smooth_fade {
            let fi_len = if is_club_pa {
                if self.start_offset_secs > 1.0 { 1.20 } else { 2.00 }
            } else if self.start_offset_secs > 1.0 {
                0.045
            } else {
                self.fade_in_secs
            };
            if local_secs < fi_len {
                smoothstep01((local_secs / fi_len) as f32)
            } else {
                1.0
            }
        } else if local_secs < 0.06 {
            (local_secs / 0.06) as f32
        } else {
            1.0
        };

        if self.smooth_fade && forced_start > 0.0 && forced_len > 0.5 && local_secs >= forced_start {
            let t = ((local_secs - forced_start) / forced_len as f64) as f32;
            if t >= 1.0 {
                self.ctrl.set_pos(self.duration_secs);
                self.ctrl.set_local_pos(local_secs);
                return None;
            }
            let swap_out = smoothstep01((t - 0.40) / 0.18);
            dj_hpf_hz = dj_hpf_hz.max(380.0 * swap_out);
            dj_sub_scale *= 1.0 - swap_out;
            fade_gain *= (t * core::f32::consts::FRAC_PI_2).cos().max(0.0);
        }

        if self.smooth_fade && self.duration_secs >= 20.0 {
            let end_cutoff = self.duration_secs - 0.30;
            if cur_pos >= end_cutoff {
                self.ctrl.set_pos(self.duration_secs);
                self.ctrl.set_local_pos(local_secs);
                return None;
            }
            let fade_window = 3.60;
            let fade_start = (end_cutoff - fade_window).max(2.0);
            if cur_pos > fade_start {
                let rem_frac = ((end_cutoff - cur_pos) / fade_window) as f32;
                fade_gain *= smoothstep01(rem_frac);
            }
        }

        let (raw_l, raw_r) = if self.in_channels == 1 {
            let m = self.next_inner_sample()?;
            (m, m)
        } else if self.in_channels == 2 {
            let l = self.next_inner_sample()?;
            let r = self.next_inner_sample().unwrap_or(l);
            (l, r)
        } else {
            // Multichannel (5.1/7.1 AAC/FLAC/WAV): fold down to stereo so the centre (vocals)
            // is kept and the whole DSP chain (fades, AGC, 3D, muffle) applies as well.
            let mut frame = [0.0f32; 8];
            let n = (self.in_channels as usize).min(frame.len());
            frame[0] = self.next_inner_sample()?;
            for slot in frame.iter_mut().take(n).skip(1) {
                *slot = self.next_inner_sample().unwrap_or(0.0);
            }
            for _ in n..(self.in_channels as usize) {
                let _ = self.next_inner_sample();
            }
            downmix_to_stereo(&frame[..n])
        };

        if (self.frames_played & 63) == 0 {
            self.ctrl.bump_heartbeat();
        }
        self.frames_played += 1;
        if (self.frames_played & 1023) == 0 {
            self.ctrl.set_pos(cur_pos);
            self.ctrl.set_local_pos(local_secs);
            let dip_min_frames = (self.sample_rate.max(8_000) as f32 * 0.55) as u32;
            self.ctrl.set_energy_dip_ready(self.dip_frames >= dip_min_frames);
        }

        // Dead-silence / long-fade outro trimmer (radio music only; podcasts/vinhetas have smooth_fade = false):
        // glides out cleanly after 1.2s of sustained silence/near-silence in the outro so listeners never think audio stopped.
        if self.smooth_fade && self.duration_secs >= 25.0 {
            let tail_window_start = (self.duration_secs - 35.0).max(self.duration_secs * 0.25);
            let peak_in = raw_l.abs().max(raw_r.abs());
            let env_alpha = if peak_in > self.tail_env { 0.015 } else { 0.0008 };
            self.tail_env += env_alpha * (peak_in - self.tail_env);

            if self.tail_fade_frames > 0 {
                let tail_fade_len = ((self.sample_rate.max(8_000) as f32) * 0.25).max(1.0);
                let rem_frac = 1.0 - (self.tail_fade_frames as f32 / tail_fade_len);
                if rem_frac <= 0.0 {
                    self.ctrl.set_pos(self.duration_secs);
                    return None;
                }
                fade_gain *= smoothstep01(rem_frac);
                self.tail_fade_frames = self.tail_fade_frames.saturating_add(1);
            } else if cur_pos >= tail_window_start {
                if self.tail_env < 0.014 {
                    self.silent_frames = self.silent_frames.saturating_add(1);
                    let limit = ((self.sample_rate.max(8_000) as u64) * 12 / 10) as u32;
                    if self.silent_frames >= limit {
                        self.tail_fade_frames = 1;
                    }
                } else if self.tail_env >= 0.018 {
                    self.silent_frames = 0;
                }
            }
        }

        let (target_pan, target_muffle, target_gain, target_mode, target_reverb) =
            self.ctrl.load_full();
        self.smooth_pan += 0.00055 * (target_pan - self.smooth_pan);
        self.smooth_muffle += 0.00040 * (target_muffle - self.smooth_muffle);
        self.smooth_gain = smooth_gain_step(self.smooth_gain, target_gain, self.sample_rate);
        self.smooth_reverb += 0.00035 * (target_reverb - self.smooth_reverb);

        let sr_f = self.sample_rate.max(8_000) as f32;
        let (native_lpf_hz, native_hpf_hz) = self.ctrl.load_native_filters();

        // 1. Acoustic Frequency Contour by playback environment:
        //    * Mode 0 (CarCabin):     clean like the game (24 Hz .. 19.5 kHz), or the per-car speaker cutoffs
        //    * Mode 1 (ClubPA):       28 Hz HPF + wide crisp highs + 102 Hz sub-bass (UNCHANGED)
        //    * Mode 2 (SmallSpeaker): 2-pole HPF + 5.8 kHz dispersion (UNCHANGED)
        //    * Mode 3 (VenueAmbient): 105 Hz HPF + 9.2 kHz ceiling/wall PA (or live RAGE cutoffs)
        //    * Mode 4 (OutdoorPA):    135 Hz HPF + 11.8 kHz open-air PA (or live RAGE cutoffs)
        //    * Mode 5 (Headphones):   24 Hz HPF + 19.5 kHz transparent personal stereo
        let coef = &mut self.coef;
        let mut hpf_alpha = |hz: f32| coef.hp(hz);
        let (hp_coeff, hf_cut_hz) = match target_mode {
            1 => ((176.0 / sr_f).clamp(0.002, 0.06), 18_500.0),
            2 => {
                let lp_hz = if native_lpf_hz >= 300 {
                    (native_lpf_hz as f32).min(5_800.0)
                } else {
                    5_800.0
                };
                ((1634.0 / sr_f).clamp(0.002, 0.06), lp_hz)
            }
            3 => {
                let hp_hz = if native_hpf_hz >= 40 {
                    (native_hpf_hz as f32).clamp(40.0, 900.0)
                } else {
                    105.0
                };
                let lp_hz = if native_lpf_hz >= 300 {
                    (native_lpf_hz as f32).min(11_500.0)
                } else {
                    9_200.0
                };
                (hpf_alpha(hp_hz), lp_hz)
            }
            4 => {
                let hp_hz = if native_hpf_hz >= 40 {
                    (native_hpf_hz as f32).clamp(40.0, 900.0)
                } else {
                    135.0
                };
                let lp_hz = if native_lpf_hz >= 300 {
                    (native_lpf_hz as f32).min(13_500.0)
                } else {
                    11_800.0
                };
                (hpf_alpha(hp_hz), lp_hz)
            }
            // 6 = carro ouvido de fora: aqui passa limpo; os cortes do jogo vem depois do nivelador.
            5 | 6 => (hpf_alpha(24.0), 19_500.0),
            _ => {
                // Sem numeros = limpo, como o jogo faz dentro do carro; com eles, cada carro com seu alto-falante.
                let hp_hz = if native_hpf_hz >= 40 { (native_hpf_hz as f32).min(240.0) } else { 24.0 };
                let lp_hz = if native_lpf_hz >= 300 { (native_lpf_hz as f32).clamp(4_500.0, 16_200.0) } else { 19_500.0 };
                (hpf_alpha(hp_hz), lp_hz)
            }
        };
        let hf_alpha = self.coef.hf(hf_cut_hz);
        self.hp_l += hp_coeff * (raw_l - self.hp_l);
        self.hp_r += hp_coeff * (raw_r - self.hp_r);
        let mut clean_l = raw_l - self.hp_l;
        let mut clean_r = raw_r - self.hp_r;
        if target_mode == 2 {
            // 2nd HPF pole (12 dB/oct @ ~260 Hz) so small speakers lack subwoofer boom.
            self.hp2_l += hp_coeff * (clean_l - self.hp2_l);
            self.hp2_r += hp_coeff * (clean_r - self.hp2_r);
            clean_l -= self.hp2_l;
            clean_r -= self.hp2_r;
        }

        // DJ mixer Equal-Power Bass-Swap 2-pole HPF (clears outgoing/incoming kicks during 8s mix)
        if dj_hpf_hz > 20.0 {
            let dj_alpha = one_pole_alpha(dj_hpf_hz, self.sample_rate);
            self.dj_hp1_l += dj_alpha * (clean_l - self.dj_hp1_l);
            self.dj_hp1_r += dj_alpha * (clean_r - self.dj_hp1_r);
            clean_l -= self.dj_hp1_l;
            clean_r -= self.dj_hp1_r;
            self.dj_hp2_l += dj_alpha * (clean_l - self.dj_hp2_l);
            self.dj_hp2_r += dj_alpha * (clean_r - self.dj_hp2_r);
            clean_l -= self.dj_hp2_l;
            clean_r -= self.dj_hp2_r;
        }

        self.fm_l += hf_alpha * (clean_l - self.fm_l);
        self.fm_r += hf_alpha * (clean_r - self.fm_r);

        let (body_l, body_r) = match target_mode {
            2 => {
                // Subtle midrange radio-body split (~900 Hz) for a genuine table-speaker timbre.
                let mid_alpha = self.coef.c900;
                self.spk_mid_l += mid_alpha * (self.fm_l - self.spk_mid_l);
                self.spk_mid_r += mid_alpha * (self.fm_r - self.spk_mid_r);
                (self.fm_l - self.spk_mid_l, self.fm_r - self.spk_mid_r)
            }
            3 => {
                // Warm architectural ceiling/wall PA presence (~1.2 kHz).
                let mid_alpha = self.coef.c1200;
                self.spk_mid_l += mid_alpha * (self.fm_l - self.spk_mid_l);
                self.spk_mid_r += mid_alpha * (self.fm_r - self.spk_mid_r);
                (self.fm_l - self.spk_mid_l, self.fm_r - self.spk_mid_r)
            }
            4 => {
                // Light open-air PA projection (~1.4 kHz).
                let mid_alpha = self.coef.c1400;
                self.spk_mid_l += mid_alpha * (self.fm_l - self.spk_mid_l);
                self.spk_mid_r += mid_alpha * (self.fm_r - self.spk_mid_r);
                (self.fm_l - self.spk_mid_l, self.fm_r - self.spk_mid_r)
            }
            _ => (0.0, 0.0),
        };

        let (club_air_hi_l, club_air_hi_r) = if target_mode == 1 {
            // Two cascaded one-poles (12 dB/oct) at 102 Hz for clean mono-coherent chest thump
            // + 4.5 kHz line-array presence split so highs sparkle cleanly on the dancefloor.
            let sub_alpha = self.coef.csub;
            self.sub1_l += sub_alpha * (clean_l - self.sub1_l);
            self.sub1_r += sub_alpha * (clean_r - self.sub1_r);
            self.sub_l += sub_alpha * (self.sub1_l - self.sub_l);
            self.sub_r += sub_alpha * (self.sub1_r - self.sub_r);

            let air_alpha = self.coef.c4500;
            self.club_air_l += air_alpha * (self.fm_l - self.club_air_l);
            self.club_air_r += air_alpha * (self.fm_r - self.club_air_r);
            (self.fm_l - self.club_air_l, self.fm_r - self.club_air_r)
        } else {
            (0.0, 0.0)
        };

        // 2. Broadcast loudness normalizer with an ITU-R BS.1770 K-weighted detector, so it
        //    levels by *perceived* loudness (what LUFS measures) instead of raw energy: speech
        //    and music, bass-heavy and acoustic tracks now land at the same perceived level.
        let kl0 = self.kw_l[0].tick(self.fm_l);
        let kl = self.kw_l[1].tick(kl0);
        let kr0 = self.kw_r[0].tick(self.fm_r);
        let kr = self.kw_r[1].tick(kr0);
        let energy = kl * kl + kr * kr; // BS.1770 sums channel mean-squares
        let rms_alpha = if energy > self.rms_sq { 0.0006 } else { 0.00008 };
        self.rms_sq += rms_alpha * (energy - self.rms_sq);

        // Real-time musical breakdown detector for Auto-DJ Club Mix-Out (2:15..2:42 window)
        let short_alpha = (1.0 / (0.25 * sr_f)).clamp(0.00002, 0.002);
        self.short_rms_sq += short_alpha * (energy - self.short_rms_sq);
        if local_secs >= 20.0 && self.short_rms_sq > AGC_GATE_KMS {
            let body_alpha = (1.0 / (12.0 * sr_f)).clamp(0.000_000_5, 0.000_02);
            self.body_rms_sq += body_alpha * (self.short_rms_sq - self.body_rms_sq);
        }
        if local_secs >= 25.0 && self.body_rms_sq > AGC_GATE_KMS * 2.0 {
            if self.short_rms_sq < self.body_rms_sq * 0.48 {
                self.dip_frames = self.dip_frames.saturating_add(1);
            } else {
                self.dip_frames = self.dip_frames.saturating_sub(2);
            }
        }
        let agc_target = if self.rms_sq > AGC_GATE_KMS {
            (AGC_TARGET_KMS / self.rms_sq).sqrt().clamp(AGC_MIN_GAIN, AGC_MAX_GAIN)
        } else {
            // Gated (near-silence): freeze the gain instead of pumping room tone up.
            self.norm_gain
        };
        // Gain-down ~10 ms (peak safety), gain-up ~1.8 s: quiet breakdowns no longer get
        // inflated within 0.2 s and then slammed into the limiter when the beat returns (pumping).
        let gain_alpha = if agc_target < self.norm_gain {
            (1.0 / (0.010 * sr_f)).clamp(0.0005, 0.005)
        } else {
            (1.0 / (1.8 * sr_f)).clamp(0.000_005, 0.000_05)
        };
        if !self.static_gain {
            self.norm_gain += gain_alpha * (agc_target - self.norm_gain);
        }

        let mut norm_l = soft_limit(self.fm_l * self.norm_gain) * fade_gain;
        let mut norm_r = soft_limit(self.fm_r * self.norm_gain) * fade_gain;
        let norm_sub_l = self.sub_l * self.norm_gain * fade_gain;
        let norm_sub_r = self.sub_r * self.norm_gain * fade_gain;
        let norm_sub_mono = 0.5 * (norm_sub_l + norm_sub_r);

        // Live RAGE 2-band parametric EQ (`0x051729D0`: `+0x35C..+0x37B`), applied AFTER AGC
        // so loudness normalization never fights RAGE's tonal cuts/boosts. Bypassed in ClubPA Mode 1.
        if target_mode != 1 {
            if (self.frames_played & 63) == 0 || self.frames_played <= 1 {
                let (h0, d0, q0, h1, d1, q1) = self.ctrl.load_native_eq();
                let key = (
                    h0,
                    (d0 * 10.0).round() as i32,
                    (q0 * 20.0).round() as i32,
                    h1,
                    (d1 * 10.0).round() as i32,
                    (q1 * 20.0).round() as i32,
                );
                if key != self.last_eq_cfg {
                    self.last_eq_cfg = key;
                    let b0 = Biquad::peaking(self.sample_rate, h0 as f32, q0, d0);
                    let b1 = Biquad::peaking(self.sample_rate, h1 as f32, q1, d1);
                    self.eq0_l = b0;
                    self.eq0_r = b0;
                    self.eq1_l = b1;
                    self.eq1_r = b1;
                }
            }
            if self.last_eq_cfg.0 > 0 && self.last_eq_cfg.1.abs() >= 3 {
                norm_l = soft_limit(self.eq0_l.tick(norm_l));
                norm_r = soft_limit(self.eq0_r.tick(norm_r));
            }
            if self.last_eq_cfg.3 > 0 && self.last_eq_cfg.4.abs() >= 3 {
                norm_l = soft_limit(self.eq1_l.tick(norm_l));
                norm_r = soft_limit(self.eq1_r.tick(norm_r));
            }
        }

        if target_mode == 6 {
            (norm_l, norm_r) = self.car_shell(norm_l, norm_r, native_lpf_hz, native_hpf_hz);
        }

        // Nightclub PA v2: mono-coherent sub-bass array + crisp line-array air + HPF hall reverb
        if target_mode == 1 {
            let floor_sub = (1.0 - self.smooth_muffle * 0.72).clamp(0.28, 1.0);
            let air_gain = 0.16
                * (1.0 - self.smooth_muffle * 1.6).clamp(0.0, 1.0)
                * self.norm_gain
                * fade_gain;
            norm_l = soft_limit(
                (norm_l * 1.12)
                    + norm_sub_mono * (CLUB_SUB_MIX * floor_sub * dj_sub_scale)
                    + club_air_hi_l * air_gain,
            );
            norm_r = soft_limit(
                (norm_r * 1.12)
                    + norm_sub_mono * (CLUB_SUB_MIX * floor_sub * dj_sub_scale)
                    + club_air_hi_r * air_gain,
            );

            let rev_mix = (self.smooth_reverb * (1.0 - self.smooth_muffle * 0.78)).clamp(0.0, 0.42);
            if rev_mix > 0.004 {
                let reverb = self
                    .club_reverb
                    .get_or_insert_with(|| ClubReverb::new(self.sample_rate));
                let (wet_l, wet_r) = reverb.process(norm_l, norm_r);
                norm_l = soft_limit(norm_l * (1.0 - rev_mix * 0.22) + wet_l * rev_mix);
                norm_r = soft_limit(norm_r * (1.0 - rev_mix * 0.22) + wet_r * rev_mix);
            }

            // Lock-free real-time club beat & sub-bass telemetry for lighting sync.
            let sub_abs = norm_sub_mono.abs();
            let air_abs = 0.5 * (club_air_hi_l.abs() + club_air_hi_r.abs());
            self.beat_fast_sub += (sub_abs - self.beat_fast_sub) * 0.0025;
            self.beat_slow_sub += (sub_abs - self.beat_slow_sub) * 0.00018;
            self.beat_air_env += (air_abs - self.beat_air_env) * 0.0018;
            self.beat_pulse *= 0.99975;
            if self.beat_fast_sub > self.beat_slow_sub * 1.26 && self.beat_fast_sub > 0.045 {
                let ratio = self.beat_fast_sub / self.beat_slow_sub.max(0.02);
                let kick = ((ratio - 1.0) * 1.4).clamp(0.0, 1.0);
                if kick > self.beat_pulse {
                    self.beat_pulse = kick;
                }
            }
            self.beat_was_club = true;
            self.beat_decim = self.beat_decim.wrapping_add(1);
            if self.beat_decim >= 512 {
                self.beat_decim = 0;
                let bass_n = (self.beat_fast_sub * 2.8).clamp(0.0, 1.0);
                let air_n = (self.beat_air_env * 4.5).clamp(0.0, 1.0);
                LIVE_CLUB_BASS.store(bass_n.to_bits(), Ordering::Relaxed);
                LIVE_CLUB_AIR.store(air_n.to_bits(), Ordering::Relaxed);
                LIVE_CLUB_BEAT.store(self.beat_pulse.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
            }
        } else if target_mode == 2 {
            // Physical table-radio / portable speaker shaping: warm midrange presence + near-mono point source.
            let mid_scale = self.norm_gain * fade_gain * 0.22;
            norm_l = soft_limit(norm_l + body_l * mid_scale);
            norm_r = soft_limit(norm_r + body_r * mid_scale);
            let mono = 0.5 * (norm_l + norm_r);
            norm_l = norm_l * 0.25 + mono * 0.75;
            norm_r = norm_r * 0.25 + mono * 0.75;
            let rev_mix = (self.smooth_reverb * (1.0 - self.smooth_muffle * 0.65)).clamp(0.0, 0.22);
            if rev_mix > 0.004 {
                let reverb = self
                    .room_reverb
                    .get_or_insert_with(|| RoomReverb::new(self.sample_rate));
                let (wet_l, wet_r) = reverb.process(norm_l, norm_r);
                norm_l = soft_limit(norm_l * (1.0 - rev_mix * 0.14) + wet_l * rev_mix);
                norm_r = soft_limit(norm_r * (1.0 - rev_mix * 0.14) + wet_r * rev_mix);
            }
        } else if target_mode == 3 {
            // VenueAmbient (bars, lounges, diners, shops): warm wall/ceiling PA + short room reverb.
            let mid_scale = self.norm_gain * fade_gain * 0.10;
            norm_l = soft_limit(norm_l + body_l * mid_scale);
            norm_r = soft_limit(norm_r + body_r * mid_scale);
            let mono = 0.5 * (norm_l + norm_r);
            norm_l = norm_l * 0.54 + mono * 0.46;
            norm_r = norm_r * 0.54 + mono * 0.46;
            let rev_mix = (self.smooth_reverb * (1.0 - self.smooth_muffle * 0.68)).clamp(0.0, 0.36);
            if rev_mix > 0.004 {
                let reverb = self
                    .room_reverb
                    .get_or_insert_with(|| RoomReverb::new(self.sample_rate));
                let (wet_l, wet_r) = reverb.process(norm_l, norm_r);
                norm_l = soft_limit(norm_l * (1.0 - rev_mix * 0.18) + wet_l * rev_mix);
                norm_r = soft_limit(norm_r * (1.0 - rev_mix * 0.18) + wet_r * rev_mix);
            }
        } else if target_mode == 4 {
            // OutdoorPA (patios, beach bars, outdoor event speakers): fuller open-air projection.
            let mid_scale = self.norm_gain * fade_gain * 0.08;
            norm_l = soft_limit(norm_l + body_l * mid_scale);
            norm_r = soft_limit(norm_r + body_r * mid_scale);
            let mono = 0.5 * (norm_l + norm_r);
            norm_l = norm_l * 0.42 + mono * 0.58;
            norm_r = norm_r * 0.42 + mono * 0.58;
            let rev_mix = self.smooth_reverb.clamp(0.0, 0.12);
            if rev_mix > 0.004 {
                let reverb = self
                    .room_reverb
                    .get_or_insert_with(|| RoomReverb::new(self.sample_rate));
                let (wet_l, wet_r) = reverb.process(norm_l, norm_r);
                norm_l = soft_limit(norm_l * (1.0 - rev_mix * 0.10) + wet_l * rev_mix);
                norm_r = soft_limit(norm_r * (1.0 - rev_mix * 0.10) + wet_r * rev_mix);
            }
        } else if target_mode == 0 && self.smooth_muffle >= 0.10 {
            // Carro ouvido da rua: e um ponto no mundo, nao um fone. O estereo largo da musica (feito
            // para quem esta dentro) fecha conforme a lataria e a distancia abafam.
            let narrow = ((self.smooth_muffle - 0.10) / 0.25).clamp(0.0, 1.0) * 0.85;
            let mono = 0.5 * (norm_l + norm_r);
            norm_l += (mono - norm_l) * narrow;
            norm_r += (mono - norm_r) * narrow;
        } else if target_mode == 0 && self.smooth_muffle < 0.10 {
            // Subtle closed car cabin reflection when doors/roof are closed.
            let rev_mix = self.smooth_reverb.clamp(0.0, 0.08);
            if rev_mix > 0.004 {
                let reverb = self
                    .room_reverb
                    .get_or_insert_with(|| RoomReverb::new(self.sample_rate));
                let (wet_l, wet_r) = reverb.process(norm_l, norm_r);
                norm_l = soft_limit(norm_l * (1.0 - rev_mix * 0.08) + wet_l * rev_mix);
                norm_r = soft_limit(norm_r * (1.0 - rev_mix * 0.08) + wet_r * rev_mix);
            }
        }

        if target_mode != 1 && self.beat_was_club {
            self.beat_was_club = false;
            self.beat_fast_sub = 0.0;
            self.beat_slow_sub = 0.0;
            self.beat_air_env = 0.0;
            self.beat_pulse = 0.0;
            self.beat_decim = 0;
            reset_live_beat();
        }

        // Real-time Broadcast FM v2 voice-activity envelope + Vocal-Pocket EQ + radialista pause swell.
        if let Some(sc) = &self.sidechain_ctrl {
            let talk_active = self.ctrl.load_vocal_pocket();
            let sc_voice = if talk_active > 0.005 { sc.load_voice_env() } else { 0.0 };

            // Pause swell: when the radialista breathes/pauses (sc_voice -> 0), let the real track
            // gently rise (~+4.7 dB, e.g. 32% -> 55%) and settle smoothly back when speech resumes.
            let target_swell = if talk_active > 0.005 {
                1.0 + talk_active * (1.0 - sc_voice) * 0.72
            } else {
                1.0
            };
            let swell_a = if target_swell > self.smooth_pause_swell {
                (1.0 / (0.180 * sr_f)).clamp(0.00005, 0.01)
            } else {
                (1.0 / (0.085 * sr_f)).clamp(0.0001, 0.02)
            };
            self.smooth_pause_swell += swell_a * (target_swell - self.smooth_pause_swell);
            norm_l *= self.smooth_pause_swell;
            norm_r *= self.smooth_pause_swell;

            // Vocal-Pocket EQ: carve a gentle speech-formant pocket (900-3600 Hz, ~-5.5 dB)
            // while keeping the track's bass (< 900 Hz) and air (> 3600 Hz) intact.
            let target_vp = talk_active * (0.25 + 0.75 * sc_voice);
            let vp_a = if target_vp > self.smooth_vocal_pocket {
                (1.0 / (0.090 * sr_f)).clamp(0.0001, 0.02)
            } else {
                (1.0 / (0.220 * sr_f)).clamp(0.00005, 0.01)
            };
            self.smooth_vocal_pocket += vp_a * (target_vp - self.smooth_vocal_pocket);
            if self.smooth_vocal_pocket > 0.004 {
                let a_lo = self.coef.c900;
                let a_hi = self.coef.c3600;
                self.vp_lo_l += a_lo * (norm_l - self.vp_lo_l);
                self.vp_lo_r += a_lo * (norm_r - self.vp_lo_r);
                self.vp_hi_l += a_hi * (norm_l - self.vp_hi_l);
                self.vp_hi_r += a_hi * (norm_r - self.vp_hi_r);
                let mid_l = self.vp_hi_l - self.vp_lo_l;
                let mid_r = self.vp_hi_r - self.vp_lo_r;
                let dip = 0.48 * self.smooth_vocal_pocket;
                norm_l -= mid_l * dip;
                norm_r -= mid_r * dip;
            }
        } else {
            let v_rms = (0.5 * (clean_l * clean_l + clean_r * clean_r)).sqrt();
            let speaking = smoothstep01(((v_rms - 0.012) / 0.045).clamp(0.0, 1.0));
            let env_a = if speaking > self.out_voice_env {
                (1.0 / (0.025 * sr_f)).clamp(0.0002, 0.04)
            } else {
                (1.0 / (0.280 * sr_f)).clamp(0.00003, 0.01)
            };
            self.out_voice_env += env_a * (speaking - self.out_voice_env);
            if self.frames_played & 63 == 0 {
                self.ctrl.set_voice_env(self.out_voice_env);
            }
        }

        // Organic weak-signal FM static for tunnels, underground garages, severe storms & dial retuning.
        // Bypassed in ClubPA Mode 1 (nightclub sound systems are never affected by FM reception).
        let target_fm = if target_mode == 1 {
            0.0
        } else {
            self.ctrl.load_fm_static()
        };
        let fm_a = if target_fm > self.smooth_fm_static {
            (1.0 / (0.12 * sr_f)).clamp(0.0001, 0.02)
        } else {
            (1.0 / (0.32 * sr_f)).clamp(0.00005, 0.01)
        };
        self.smooth_fm_static += fm_a * (target_fm - self.smooth_fm_static);
        if target_mode != 1 && self.smooth_fm_static > 0.005 {
            let mut s = self.fm_rng;
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            self.fm_rng = s;
            let white = ((s & 0xFFFF) as f32 / 32_768.0) - 1.0;
            let hp_a = self.coef.c900;
            let lp_a = self.coef.c5200;
            self.fm_hp += hp_a * (white - self.fm_hp);
            let bp = white - self.fm_hp;
            self.fm_lp += lp_a * (bp - self.fm_lp);
            let depth = self.smooth_fm_static.clamp(0.0, 1.0);
            let hiss = self.fm_lp * (0.045 * depth);
            let sig_keep = 1.0 - 0.16 * depth;
            let mono_blend = 0.55 * depth;
            let m = 0.5 * (norm_l + norm_r);
            norm_l = soft_limit((norm_l * (1.0 - mono_blend) + m * mono_blend) * sig_keep + hiss);
            norm_r = soft_limit((norm_r * (1.0 - mono_blend) + m * mono_blend) * sig_keep + hiss * 0.94);
        }

        if target_mode == 0 && (self.frames_played & 63) == 0 {
            self.wear.want_rattle = f32::from_bits(self.ctrl.rattle_bits.load(Ordering::Relaxed));
            self.wear.want_wind = f32::from_bits(self.ctrl.wind_bits.load(Ordering::Relaxed));
        }
        if target_mode == 0 && self.wear.busy() {
            (norm_l, norm_r) = self.wear.tick(norm_l, norm_r, sr_f);
        }

        // Raio: de 2 a 4 estalos curtos em menos de meio segundo, por cima da musica.
        let zap = self.ctrl.zap_bits.load(Ordering::Relaxed);
        if zap != self.zap_seen {
            self.zap_seen = zap;
            if target_mode == 0 {
                self.zap_left = (sr_f * (0.18 + 0.24 * (zap & 0xFF) as f32 / 255.0)) as u32;
                self.zap_amp = 0.35 + 0.65 * (zap & 0xFF) as f32 / 255.0;
            }
        }
        if self.zap_left > 0 || self.zap_amp > 0.001 {
            let mut s = self.fm_rng;
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            self.fm_rng = s;
            if self.zap_left > 0 {
                self.zap_left -= 1;
                // Outro galho do raio: uns 9 por segundo.
                if (s >> 8) as f32 / 16_777_216.0 < 9.0 / sr_f {
                    self.zap_amp = self.zap_amp.max(0.4 + 0.5 * (s & 0xFF) as f32 / 255.0);
                }
            }
            self.zap_amp *= 1.0 - (1.0 / (0.035 * sr_f)).min(0.5);
            let white = ((s & 0xFFFF) as f32 / 32_768.0) - 1.0;
            self.zap_hp += self.coef.c1100 * (white - self.zap_hp);
            let crack = (white - self.zap_hp) * 0.13 * self.zap_amp;
            let keep = 1.0 - 0.30 * self.zap_amp;
            norm_l = soft_limit(norm_l * keep + crack);
            norm_r = soft_limit(norm_r * keep + crack * 0.92);
        }

        // Batida: o radio falha e chia por menos de 1 s. A musica continua por baixo o tempo todo
        // (nunca menos de 58% do volume) e a contagem termina sozinha, venha ou nao outro comando.
        let crash = self.ctrl.load_crash();
        if crash != self.crash_seen {
            self.crash_seen = crash;
            if target_mode == 0 {
                self.crash_force = (crash & 0xFF) as f32 / 255.0;
                self.crash_total = (sr_f * (0.30 + 0.50 * self.crash_force)) as u32 + 1;
                self.crash_left = self.crash_total;
                self.crash_gate = 1.0;
            }
        }
        if self.crash_left > 0 || self.crash_env > 0.002 {
            self.crash_left = self.crash_left.saturating_sub(1);
            let left = self.crash_left as f32 / self.crash_total as f32;
            let target = left.sqrt() * (0.45 + 0.55 * self.crash_force);
            self.crash_env += (1.0 / (0.004 * sr_f)).min(1.0) * (target - self.crash_env);
            let mut s = self.fm_rng;
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            self.fm_rng = s;
            // O mau contato: abre e fecha ao acaso, umas 30 vezes por segundo.
            if (s >> 8) as f32 / 16_777_216.0 < 30.0 / sr_f {
                self.crash_gate = if s & 1 == 0 { 1.0 } else { 0.15 };
            }
            let white = ((s & 0xFFFF) as f32 / 32_768.0) - 1.0;
            self.fm_hp += self.coef.c700 * (white - self.fm_hp);
            self.fm_lp += self.coef.c6500 * (white - self.fm_hp - self.fm_lp);
            let depth = self.crash_env * self.crash_gate;
            let keep = 1.0 - 0.42 * depth;
            let hiss = self.fm_lp * (0.16 * depth);
            norm_l = soft_limit(norm_l * keep + hiss);
            norm_r = soft_limit(norm_r * keep + hiss * 0.94);
        }

        // Clean stereo path inside vehicle cabin / headphones (or dead-ahead on dancefloor)
        if self.smooth_pan.abs() < 0.003 && self.smooth_muffle < 0.003 {
            self.lp_l = norm_l;
            self.lp_r = norm_r;
            self.lp2_l = norm_l;
            self.lp2_r = norm_r;
            self.alpha_l = 1.0;
            self.alpha_r = 1.0;
            let out_l = soft_limit(norm_l * self.smooth_gain);
            let out_r = soft_limit(norm_r * self.smooth_gain);
            if self.sidechain_ctrl.is_some() {
                self.feel.hear(out_l, out_r, sr_f);
            }
            self.pending_right = Some(out_r);
            return Some(out_l);
        }

        // Balanced binaural stereo pan + subtle head-shadow HF roll-off on far ear
        let (gain_l, gain_r) = balanced_spatial_pan_gains(self.smooth_pan, target_mode);

        let shadow_scale = if target_mode == 1 { 0.06 } else { 0.12 };
        let shadow_l = (self.smooth_pan.max(0.0)) * shadow_scale;
        let shadow_r = (-self.smooth_pan.min(0.0)) * shadow_scale;
        let muf_l = (self.smooth_muffle + shadow_l).clamp(0.0, 0.95);
        let muf_r = (self.smooth_muffle + shadow_r).clamp(0.0, 0.95);

        if (self.frames_played & 31) == 0 || self.frames_played <= 1 {
            self.alpha_l = muffle_to_lpf_alpha(muf_l, self.sample_rate);
            self.alpha_r = muffle_to_lpf_alpha(muf_r, self.sample_rate);
        }

        self.lp_l += self.alpha_l * (norm_l - self.lp_l);
        self.lp_r += self.alpha_r * (norm_r - self.lp_r);
        // Segundo polo: de longe/atras de lataria o agudo some de verdade (12 dB/oitava),
        // perto continua o filtro suave de sempre.
        self.lp2_l += self.alpha_l * (self.lp_l - self.lp2_l);
        self.lp2_r += self.alpha_r * (self.lp_r - self.lp2_r);
        let steep = ((self.smooth_muffle - 0.25) / 0.35).clamp(0.0, 1.0);
        let lp_out_l = self.lp_l + (self.lp2_l - self.lp_l) * steep;
        let lp_out_r = self.lp_r + (self.lp2_r - self.lp_r) * steep;

        // Concrete wall mono sub-bass bleed when outside club door or inside bathroom/corridor
        let (filtered_l, filtered_r) = if target_mode == 1 && self.smooth_muffle > 0.15 {
            let wall_thump = (self.smooth_muffle * 0.62).clamp(0.0, 0.58);
            (
                lp_out_l + norm_sub_mono * wall_thump,
                lp_out_r + norm_sub_mono * wall_thump,
            )
        } else {
            (lp_out_l, lp_out_r)
        };

        // Blend subtle cross-feed when strongly panned in 3D space so mono/hard-panned stems place naturally
        let mono_mix = 0.5 * (filtered_l + filtered_r);
        let spatial_blend = self.smooth_pan.abs() * 0.45;
        let src_l = filtered_l * (1.0 - spatial_blend) + mono_mix * spatial_blend;
        let src_r = filtered_r * (1.0 - spatial_blend) + mono_mix * spatial_blend;

        let out_l = soft_limit(src_l * gain_l * self.smooth_gain);
        let out_r = soft_limit(src_r * gain_r * self.smooth_gain);
        if self.sidechain_ctrl.is_some() {
            self.feel.hear(out_l, out_r, sr_f);
        }
        self.pending_right = Some(out_r);
        Some(out_l)
    }
}

impl<S: Source<Item = f32>> Source for SpatialSource<S> {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.out_channels
    }
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.pending_right = None;
        self.inner.try_seek(pos)
    }
}

/// Short 20 ms filtered FM radio tuning static click synthesized procedurally on station change.
struct TuningClickSource {
    pos: usize,
    total: usize,
    rng: u64,
    lp: f32,
    ctrl: Arc<SpatialControl>,
}

impl TuningClickSource {
    fn new(ctrl: Arc<SpatialControl>) -> Self {
        Self {
            pos: 0,
            total: 900, // ~20 ms crisp switch click at 44,100 Hz
            rng: 0x9E37_79B9_7F4A_7C15,
            lp: 0.0,
            ctrl,
        }
    }
}

impl Iterator for TuningClickSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.pos >= self.total {
            return None;
        }
        if self.pos == 0 {
            self.ctrl.bump_heartbeat();
        }
        let i = self.pos as f32;
        self.pos += 1;
        // Fast xorshift64 white noise -> gentle 1-pole filter + fast exponential decay
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        let raw = ((self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / 16_777_216.0) * 2.0 - 1.0;
        self.lp += 0.28 * (raw - self.lp);
        let env = (-i / (self.total as f32 * 0.28)).exp();
        let gain = self.ctrl.load().2.clamp(0.0, 1.0);
        Some((raw - self.lp) * env * 0.14 * gain)
    }
}

impl Source for TuningClickSource {
    fn current_frame_len(&self) -> Option<usize> {
        Some(self.total.saturating_sub(self.pos))
    }
    fn channels(&self) -> u16 {
        1
    }
    fn sample_rate(&self) -> u32 {
        44_100
    }
    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_millis(20))
    }
}

/// Aceita `null` (`None`), array `[...]` (`Some(vec)`), ou `{}` vazio (`Some(vec![])`), porque
/// `json.encode({})` no Luau serializa tabela vazia como objeto `{}` em vez de `[]`.
fn de_opt_lua_vec<'de, D, T>(deserializer: D) -> Result<Option<Vec<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let val = Option::<serde_json::Value>::deserialize(deserializer)?;
    match val {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Array(arr)) => {
            serde_json::from_value(serde_json::Value::Array(arr))
                .map(Some)
                .map_err(serde::de::Error::custom)
        }
        Some(serde_json::Value::Object(map)) if map.is_empty() => Ok(Some(Vec::new())),
        Some(other) => Err(serde::de::Error::custom(format!(
            "esperado array ou objeto vazio, recebido {other}"
        ))),
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum PlayerCmd {
    Sync,
    Rescan,
    /// O Luau informa o tamanho real do F3 na tela: fator do painel e lado do cartao em pixels.
    /// Tambem pede 1x por aqui quando o VISE recusa a imagem grande.
    SetUiScale {
        scale: f32,
        #[serde(default)]
        tile: Option<u32>,
    },
    Select {
        station: String,
        #[serde(default)]
        toggle: bool,
        #[serde(default)]
        after_current: bool,
    },
    PlayTrack {
        station: String,
        track_query: String,
        #[serde(default)]
        start_secs: f64,
    },
    UpsertClub {
        club: serde_json::Value,
    },
    RemoveClub {
        x: f64,
        y: f64,
        z: f64,
        #[serde(default)]
        interior_id: i32,
    },
    Stop,
    TogglePause,
    Next,
    Prev,
    #[serde(skip)]
    StepDelta {
        delta: isize,
    },
    Seek {
        delta: f64,
    },
    Volume {
        value: f32,
    },
    /// Volume do carrossel de radios: vale para as nossas e para as originais.
    WheelVolume {
        value: f32,
    },
    /// Aparelho em uso: 0 teclado, 1 controle Xbox, 2 controle PlayStation.
    PadKind {
        value: u8,
    },
    SetDuck {
        factor: f32,
        #[serde(default)]
        auto_pause: bool,
        #[serde(default)]
        game_paused: bool,
        #[serde(default)]
        car_only: Option<bool>,
        #[serde(default)]
        pan: f32,
        #[serde(default)]
        muffle: f32,
        #[serde(default)]
        acoustic_mode: u8,
        #[serde(default)]
        reverb: f32,
        #[serde(default)]
        native_lpf: u32,
        #[serde(default)]
        native_hpf: u32,
        #[serde(default)]
        fm_static: f32,
        #[serde(default)]
        eq0_hz: u16,
        #[serde(default)]
        eq0_db: f32,
        #[serde(default)]
        eq0_q: f32,
        #[serde(default)]
        eq1_hz: u16,
        #[serde(default)]
        eq1_db: f32,
        #[serde(default)]
        eq1_q: f32,
        #[serde(default)]
        native_lq: f32,
        #[serde(default)]
        native_hq: f32,
    },
    SetContext {
        #[serde(default = "default_unknown_hour")]
        hour: i32,
        #[serde(default)]
        rain: f32,
        #[serde(default)]
        speed_kmh: f32,
        #[serde(default)]
        wanted: i32,
        #[serde(default)]
        in_vehicle: bool,
        #[serde(default)]
        in_club: bool,
        #[serde(default)]
        vehicle_model: String,
        #[serde(default)]
        vehicle_id: u64,
        #[serde(default)]
        vehicle_is_rare: bool,
        #[serde(default)]
        airborne: bool,
        #[serde(default)]
        stunt_jump: bool,
        #[serde(default)]
        slow_mo: bool,
        #[serde(default)]
        crash_pulse: u64,
        #[serde(default)]
        speaker_active: bool,
        #[serde(default)]
        headphones_active: bool,
        #[serde(default)]
        dialogue: bool,
    },
    SetMode {
        car_only: bool,
        #[serde(default)]
        notify: bool,
    },
    SetMenuMusic {
        enabled: bool,
    },
    SetWeatherFx {
        #[serde(default)]
        storm_sky: Option<bool>,
        #[serde(default)]
        no_heat_haze: Option<bool>,
    },
    ToggleSmartRadio {
        #[serde(default)]
        notify: bool,
    },
    ToggleDj {
        #[serde(default)]
        notify: bool,
    },
    /// Radio de um carro vizinho (NPC): `key` identifica o carro, para ele manter a mesma estacao.
    NeighborPlay {
        key: String,
        /// Onde o carro esta: cada regiao ouve mais um tipo de radio.
        #[serde(default)]
        x: Option<f32>,
        #[serde(default)]
        y: Option<f32>,
        /// A radio que este carro ja tinha (o que o jogador dirigiu, ou ja ouvido).
        #[serde(default)]
        station: Option<String>,
    },
    /// Liga a escuta do grave (`latest_kick`); desligada, ela nao custa nada.
    Feel {
        on: bool,
    },
    /// Boletim do tempo: a locutora fala na primeira brecha, se ainda valer em `secs` segundos.
    WeatherTalk {
        topic: String,
        #[serde(default)]
        secs: f32,
    },
    /// O carro bateu (`force` de 0 a 1): o radio chia por um instante.
    CarCrash {
        #[serde(default)]
        force: f32,
    },
    /// Caiu um raio: um estalo no radio do carro.
    RadioZap {
        #[serde(default)]
        force: f32,
    },
    /// O estado do carro no som: alto-falante solto e vento.
    CarWear {
        #[serde(default)]
        rattle: f32,
        #[serde(default)]
        wind: f32,
    },
    NeighborSpatial {
        #[serde(default)]
        gain: f32,
        #[serde(default)]
        pan: f32,
        #[serde(default)]
        muffle: f32,
        /// 6 = com os numeros do jogo (abaixo); 0 = o jeito antigo.
        #[serde(default)]
        mode: u8,
        #[serde(default)]
        lpf: u32,
        #[serde(default)]
        hpf: u32,
        #[serde(default)]
        q: (f32, f32),
        #[serde(default)]
        eq: (u16, f32, f32, u16, f32, f32),
    },
    /// Onde o jogador esta: o plugin so guarda os carros perto dele. `own` e a fonte do carro dele.
    CarEars {
        x: f32,
        y: f32,
        z: f32,
        #[serde(default)]
        own: String,
    },
    NeighborStop,
    ToggleRareVehicle {
        model: String,
        #[serde(default)]
        label: String,
    },
    /// Religar depois de desligar: recarrega o script (VISE observa a pasta), que monta a roda do
    /// zero. Recolocar estacoes na mesma sessao do script derruba o jogo.
    ReloadScript,
    SetEnabled {
        enabled: bool,
        #[serde(default)]
        notify: bool,
    },
    SetCategory {
        index: usize,
    },
    SetScroll {
        #[serde(default)]
        row: usize,
    },
    SetWheelMeta {
        #[serde(default, deserialize_with = "de_opt_lua_vec")]
        hashes: Option<Vec<u32>>,
        #[serde(default, deserialize_with = "de_opt_lua_vec")]
        pic_binds: Option<Vec<String>>,
        #[serde(default)]
        active_hash: Option<u32>,
        #[serde(default)]
        song_hash: Option<u32>,
        #[serde(default)]
        artist_hash: Option<u32>,
        #[serde(default)]
        mute_stock: Option<bool>,
        #[serde(default)]
        mute_world_emitters: Option<bool>,
    },
    /// Liga ou desliga um mod da aba Extras (posicao na lista `mod_cards`).
    ToggleMod {
        idx: usize,
    },
    ShowToast {
        title: String,
        subtitle: String,
        #[serde(default)]
        accent: Option<String>,
        #[serde(default)]
        progress: Option<f32>,
    },
    SetUiState {
        #[serde(default, deserialize_with = "de_opt_lua_vec")]
        wheel_slots: Option<Vec<String>>,
        #[serde(default)]
        modal_open: Option<bool>,
        #[serde(default)]
        modal_target: Option<String>,
        #[serde(default)]
        modal_idx: Option<usize>,
        #[serde(default)]
        mission_sound: Option<bool>,
        #[serde(default)]
        car_voices: Option<bool>,
        /// Modo da roda do carro (tecla Q): "quatro", "todas" ou "original", so para desenhar o F3.
        #[serde(default)]
        wheel_mode: Option<String>,
        #[serde(default)]
        f3_section: Option<String>,
        #[serde(default)]
        extras_idx: Option<usize>,
        #[serde(default)]
        wx_boost: Option<bool>,
        #[serde(default)]
        storm_sky: Option<bool>,
        #[serde(default)]
        no_heat_haze: Option<bool>,
        #[serde(default)]
        menu_music: Option<bool>,
        #[serde(default)]
        varied_login: Option<bool>,
        #[serde(default)]
        immersion_mode: Option<String>,
        #[serde(default)]
        smart_trunk_mode: Option<String>,
    },
    #[serde(skip)]
    Shutdown,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaybackSnapshot {
    pub active_station: Option<String>,
    pub active_name: Option<String>,
    pub active_mode: Option<StationMode>,
    pub active_accent: Option<String>,
    pub active_cover_slot: Option<usize>,
    pub playing: bool,
    pub paused: bool,
    pub auto_paused: bool,
    pub is_vinheta: bool,
    pub mission_active: bool,
    pub clubs_gen: u64,
    pub track_title: String,
    pub track_artist: String,
    pub obs_lo: u64,
    pub obs_hi: u64,
    pub obs_station_hash: u32,
    pub obs_seq: u64,
    pub we_id: u64,
    pub we_station_hash: u32,
    pub we_x: f32,
    pub we_y: f32,
    pub we_z: f32,
    pub we_vol: f32,
    pub we_indoor: bool,
    pub we_seq: u64,
    pub we_vt_kind: u8,
    pub we_lpf_hz: u32,
    pub we_hpf_hz: u32,
    pub we_env_wet: f32,
    pub we_occ_pct: u8,
    pub we_eq0_hz: u16,
    pub we_eq0_db: f32,
    pub we_eq0_q: f32,
    pub we_eq1_hz: u16,
    pub we_eq1_db: f32,
    pub we_eq1_q: f32,
    pub track_index: usize,
    pub track_count: usize,
    pub elapsed: f64,
    pub duration: f64,
    pub volume: f32,
    pub duck: f32,
    pub stations_dir: String,
    pub error: Option<String>,
    pub stations: Vec<StationSummary>,
}

pub struct AudioEngine {
    cmd_tx: Sender<PlayerCmd>,
    join: Option<JoinHandle<()>>,
}

impl AudioEngine {
    pub fn start(scripts_dir: PathBuf, stations_dir: PathBuf, poll_storage: bool) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<PlayerCmd>();

        let join = thread::Builder::new()
            .name("vicewaves-audio".to_string())
            .spawn(move || {
                audio_thread_main(scripts_dir, stations_dir, poll_storage, cmd_rx)
            })
            .ok();

        Self {
            cmd_tx,
            join,
        }
    }

    pub fn send(&self, cmd: PlayerCmd) -> bool {
        self.cmd_tx.send(cmd).is_ok()
    }

    /// Drains queued state JSON payloads and returns only the newest one so the UI stays fresh.
    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.send(PlayerCmd::Shutdown);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

struct EngineState {
    scripts_dir: PathBuf,
    stations_dir: PathBuf,
    stations: Vec<Station>,
    /// Decoded `TILE_DIM x TILE_DIM` RGBA8 cover image per station index (kept in RAM so
    /// tile re-renders on badge/resume changes are instant with zero disk I/O).
    station_covers: Vec<Option<RgbaImage>>,
    radio_clocks: Vec<Option<RadioClock>>,
    cover_epoch: u64,
    persisted: PersistedState,
    active_station_idx: Option<usize>,
    active_live_meta: Option<Arc<Mutex<LiveStreamMeta>>>,
    active_live_meta_seq: u64,
    track_index: usize,
    vinheta_index: usize,
    songs_since_vinheta: usize,
    is_vinheta: bool,
    current_title: String,
    current_artist: String,
    current_duration: f64,
    last_club_track_key: String,
    user_paused: bool,
    auto_paused: bool,
    game_paused: bool,
    vm_suspended_paused: bool,
    keep_playing_in_menu: bool,
    menu_duck_active: bool,
    mod_enabled: bool,
    car_only: bool,
    active_category: usize,
    grid_scroll_row: usize,
    volume: f32,
    wheel_volume: f32,
    duck: f32,
    spatial: Arc<SpatialControl>,
    vinheta_spatial: Arc<SpatialControl>,
    last_error: Option<String>,
    rng_state: u64,
    stream: Option<OutputStream>,
    stream_handle: Option<OutputStreamHandle>,
    sink: Option<Sink>,
    outgoing_sink: Option<Sink>,
    outgoing_spatial: Arc<SpatialControl>,
    pending_club_mix_in: bool,
    club_set_slot: u8,
    club_intl_bag: Vec<(usize, usize)>,
    club_funk_bag: Vec<(usize, usize)>,
    club_last_picked: Option<(usize, usize)>,
    /// Estacao de onde o 2x2 tirou a proxima musica, quando nao e a que esta no ar.
    club_pick_origin: Option<String>,
    /// Musica no ar de verdade e a estacao dona dela. Na pista o 2x2 toca faixas de outras estacoes,
    /// entao `active_station_idx` + `track_index` apontam para outro arquivo.
    playing_track: Option<(String, TrackInfo)>,
    vinheta_sink: Option<Sink>,
    vinheta_duration: f64,
    vinheta_title: String,
    vinheta_triggered_for_track: bool,
    waiting_next_track_for_vinheta: bool,
    music_dj_duck: f32,
    last_pan: f32,
    last_muffle: f32,
    last_acoustic_mode: u8,
    last_reverb: f32,
    last_native_lpf: u32,
    last_native_hpf: u32,
    last_native_q: (f32, f32),
    last_fm_static: f32,
    last_wear: (f32, f32),
    last_eq: (u16, f32, f32, u16, f32, f32),
    last_heartbeat: u64,
    last_heartbeat_at: Instant,
    // Dirty-tracking keys so UI canvases only re-rasterize when something actually changed
    last_header_key: String,
    last_footer_key: String,
    last_tile_keys: [String; MAX_TILE_SLOTS],
    wheel_slots: Vec<String>,
    f3_section: String,
    extras_idx: usize,
    /// Outros mods instalados (lidos ao abrir a aba) e os plugins que o jogo carregou ao abrir.
    mod_cards: Vec<crate::mods::ModCard>,
    loaded_mod_plugins: Vec<String>,
    ui_wx_boost: bool,
    ui_storm_sky: bool,
    ui_no_heat_haze: bool,
    ui_menu_music: bool,
    ui_varied_login: bool,
    ui_immersion_mode: String,
    ui_smart_trunk_mode: String,
    modal_open: bool,
    modal_target: Option<String>,
    modal_idx: usize,
    last_modal_key: String,
    clubs_gen: u64,
    pending_next_station: Option<String>,
    engine_started_at: Instant,
    game_ctx: GameContext,
    /// Ambos em segundos do relogio de escuta (`listen_now`), nao do relogio da sessao.
    context_last_used: HashMap<VinhetaContext, f64>,
    clip_last_used: HashMap<PathBuf, f64>,
    /// Relogio de escuta: o salvo das sessoes anteriores + o tocado nesta sessao.
    listen_base_secs: f64,
    listen_session_secs: f64,
    last_listen_tick: Instant,
    recent_vinhetas: Vec<PathBuf>,
    active_vinheta_clip_idx: Option<usize>,
    last_any_vinheta_secs: f64,
    station_tuned_at_secs: f64,
    /// Estacoes (por id) que ja abriram com musica gancho nesta sessao do jogo.
    hooked_this_session: HashSet<String>,
    /// Quando o jogador saiu de cada estacao (voltar bem depois recomeca com uma fila nova).
    station_left_at: HashMap<String, Instant>,
    /// Musicas ja ouvidas, entre sessoes (ver `rotation`).
    heard: crate::rotation::Heard,
    /// A musica daquela noite: o que tocava nos momentos fortes (ver `memories`).
    memories: crate::memories::Memories,
    /// Musica tocando e quantos segundos dela foram ouvidos (NaN = ja anotada).
    hearing: (PathBuf, f64),
    high_speed_since_secs: Option<f64>,
    rain_since_secs: Option<f64>,
    driving_since_secs: Option<f64>,
    forced_next_track: Option<ForcedNextTrack>,
    smart_cfg: SmartRadioConfig,
    smart_pool: SmartRadioPool,
    smart_radio_enabled: bool,
    /// "DJ entre as músicas": false silences every vinheta (Falando / Calado no F3).
    dj_enabled: bool,
    /// Mirror of the luau "Boate durante missão" choice, only for drawing the F3.
    mission_original_sound: bool,
    car_voices: bool,
    /// Espelho do modo da roda do carro (tecla Q no F3): "quatro", "todas" ou "original".
    wheel_mode: String,
    /// Radio do carro vizinho: um so por vez, sempre abafado e baixo (luau manda o ganho).
    neighbor_sink: Option<Sink>,
    neighbor_spatial: Arc<SpatialControl>,
    neighbor_key: Option<String>,
    neighbor_memory: HashMap<String, (usize, usize)>,
    /// A ultima radio que tocou num carro da rua, e quando.
    neighbor_heard: Option<(usize, f64)>,
    neighbor_stop_at: Option<f64>,
    neighbor_last_cmd: f64,
    neighbor_at: Option<(f32, f32)>,
    /// Boletim do tempo esperando uma brecha: assunto e ate quando ele ainda e verdade.
    pending_talk: Option<(String, f64)>,
    last_talk: &'static str,
    queued_smart_scene: Option<PendingSmartScene>,
    chase_escaped_at_secs: f64,
    /// Quando a fala do DJ foi interrompida por sair do carro (radio em pausa automatica).
    voice_paused_at_secs: Option<f64>,
    last_smart_scene_secs: f64,
    last_smart_reaction_secs: f64,
    seen_rare_vehicle_ids: Vec<u64>,
    wanted_high_since_secs: Option<f64>,
    wanted_clear_since_secs: Option<f64>,
    in_active_chase_scene: bool,
    /// A musica atual ja esta sumindo para dar lugar a faixa da cena.
    scene_handover_fade: bool,
    /// Energia medida de cada faixa de radio (clima por hora e tempo).
    track_energy: crate::mood::EnergyMap,
    air_jump: AirJumpTracker,
    last_crash_at_secs: f64,
    /// Entrada suave da voz por cima da musica: (de, para, inicio, duracao) do abaixar da musica.
    dj_duck_ramp: Option<(f32, f32, f64, f64)>,
    /// A voz espera a musica baixar antes de comecar (relogio da sessao).
    pending_voice_play_at: Option<f64>,
    last_dialogue_at_secs: f64,
    /// Voz do DJ sumindo porque o jogo comecou um dialogo: (inicio, duracao).
    dj_voice_fade_out: Option<(f64, f64)>,
    speaker_since_secs: Option<f64>,
    headphones_since_secs: Option<f64>,
    recent_smart_tracks: Vec<PathBuf>,
    podcast_pending_episode: Option<(usize, f64)>,
    vinheta_is_podcast_intro: bool,
    vinheta_handover_started: bool,
    state_save_dirty: bool,
    save_now: bool,
    quick_start: bool,
    last_state_save_at: Instant,
    /// Pre-measured static gain per voice clip path (`None` = could not measure -> AGC).
    voice_gain_cache: HashMap<PathBuf, Option<f32>>,
}

fn auto_dj_rules_for(mode: StationMode, club_playback: bool, dancefloor: bool) -> (bool, bool) {
    let mix = club_playback && mode == StationMode::Radio;
    (mix, mix && dancefloor)
}

fn should_start_club_crossfade(
    (in_club, can_cut): (bool, bool),
    is_vinheta: bool,
    has_sink: bool,
    has_outgoing: bool,
    duration: f64,
    elapsed: f64,
    local_played: f64,
    // Acabou de passar um auge? / Esta no auge agora? / Em cima do primeiro tempo do compasso?
    (after_peak, in_peak, on_bar): (bool, bool, bool),
) -> bool {
    if !in_club || is_vinheta || !has_sink || has_outgoing || duration < 25.0 {
        return false;
    }
    let rem = (duration - elapsed).max(0.0);
    if rem <= (CLUB_CROSSFADE_SECS + 0.5) && rem > 0.8 {
        return true;
    }
    if !can_cut {
        return false;
    }
    // Falta pouco: deixa terminar inteira em vez de cortar faltando meio minuto.
    if !on_bar || rem < 40.0 {
        return false;
    }
    if local_played >= CLUB_HARD_MIXOUT_START_SECS
        || (local_played >= CLUB_LONG_SECS && !in_peak)
        || (local_played >= CLUB_SMART_WINDOW_START_SECS && after_peak)
    {
        return true;
    }
    false
}

impl EngineState {
    fn new(scripts_dir: PathBuf, stations_dir: PathBuf) -> Self {
        crate::stations::unpack_dropped_packs(&stations_dir);
        crate::stations::sync_clubs_json(&scripts_dir, &stations_dir);
        // Ate a 0.7.5 uma unica falha de memoria gravava este aviso e o F3 ficava borrado para
        // sempre. Agora a reserva vale so para a sessao em que faltou memoria.
        for old in ["vicewaves_ui_1x.txt", "vicewaves_ui_1x_v2.txt"] {
            let _ = std::fs::remove_file(scripts_dir.join(".data").join(old)); // pode nao existir
        }
        let persisted = load_persisted_state(&stations_dir);
        let smart_cfg = load_smart_radio_config(&stations_dir);
        let smart_pool = scan_smart_radio_pool(&stations_dir);
        let smart_radio_enabled = persisted.smart_radio_enabled && smart_cfg.enabled;
        let dj_enabled = persisted.dj_enabled;
        let volume = persisted.volume.unwrap_or(0.75).clamp(0.0, 1.0);
        let wheel_volume = persisted.wheel_volume.filter(|v| v.is_finite()).unwrap_or(1.0).clamp(0.0, 1.0);
        publish_wheel_volume(wheel_volume);
        let mut stations = scan_stations(&stations_dir);
        append_world_radios(&stations_dir, &mut stations);
        let station_covers = Self::decode_station_covers(&mut stations);
        Self::export_wheel_tiles(&scripts_dir, &stations, &station_covers);
        let mut default_wheel_slots: Vec<String> = Vec::new();
        for st in &stations {
            if default_wheel_slots.len() < 16 && st.wheel == Some(true) {
                default_wheel_slots.push(st.id.clone());
            }
        }
        for st in &stations {
            if default_wheel_slots.len() < 16
                && !default_wheel_slots.contains(&st.id)
                && st.wheel != Some(false)
                && !st.club
                && !st.is_live
            {
                default_wheel_slots.push(st.id.clone());
            }
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x5649_4345_5741_5645);
        let radio_paths: Vec<PathBuf> = stations
            .iter()
            .filter(|s| s.mode == StationMode::Radio && !s.club)
            .flat_map(|s| s.tracks.iter().map(|t| t.path.clone()))
            .collect();
        let track_energy = crate::mood::start_energy_scan(stations_dir.clone(), radio_paths);
        let heard_dir = stations_dir.clone();

        let loaded_mod_plugins = crate::mods::loaded_plugins(&scripts_dir);
        let mod_cards = crate::mods::scan(&scripts_dir, &loaded_mod_plugins);
        let mut engine = Self {
            track_energy,
            scripts_dir,
            stations_dir,
            stations,
            station_covers,
            radio_clocks: Vec::new(),
            cover_epoch: 1,
            persisted,
            active_station_idx: None,
            active_live_meta: None,
            active_live_meta_seq: 0,
            track_index: 0,
            vinheta_index: 0,
            songs_since_vinheta: 0,
            is_vinheta: false,
            current_title: String::new(),
            current_artist: String::new(),
            current_duration: 0.0,
            last_club_track_key: String::new(),
            user_paused: false,
            auto_paused: false,
            game_paused: false,
            vm_suspended_paused: false,
            keep_playing_in_menu: false,
            menu_duck_active: false,
            mod_enabled: true,
            car_only: true,
            active_category: 0,
            grid_scroll_row: 0,
            volume,
            wheel_volume,
            duck: 1.0,
            spatial: Arc::new(SpatialControl::new()),
            vinheta_spatial: Arc::new(SpatialControl::new()),
            last_error: None,
            rng_state: seed | 1,
            stream: None,
            stream_handle: None,
            sink: None,
            outgoing_sink: None,
            outgoing_spatial: Arc::new(SpatialControl::new()),
            pending_club_mix_in: false,
            club_set_slot: 0,
            club_intl_bag: Vec::new(),
            club_funk_bag: Vec::new(),
            club_last_picked: None,
            club_pick_origin: None,
            playing_track: None,
            vinheta_sink: None,
            vinheta_duration: 0.0,
            vinheta_title: String::new(),
            vinheta_triggered_for_track: false,
            waiting_next_track_for_vinheta: false,
            music_dj_duck: 1.0,
            last_pan: 0.0,
            last_muffle: 0.0,
            last_acoustic_mode: 0,
            last_reverb: 0.0,
            last_native_lpf: 0,
            last_native_hpf: 0,
            last_native_q: (0.0, 0.0),
            last_fm_static: 0.0,
            last_wear: (0.0, 0.0),
            last_eq: (0, 0.0, 1.0, 0, 0.0, 1.0),
            last_heartbeat: 0,
            last_heartbeat_at: Instant::now(),
            last_header_key: String::new(),
            last_footer_key: String::new(),
            last_tile_keys: std::array::from_fn(|_| String::new()),
            wheel_slots: default_wheel_slots,
            f3_section: "radio".to_string(),
            extras_idx: 0,
            mod_cards,
            loaded_mod_plugins,
            ui_wx_boost: true,
            ui_storm_sky: true,
            ui_no_heat_haze: true,
            ui_menu_music: false,
            ui_varied_login: true,
            ui_immersion_mode: "all".to_string(),
            ui_smart_trunk_mode: "manual".to_string(),
            modal_open: false,
            modal_target: None,
            modal_idx: 4,
            last_modal_key: String::new(),
            clubs_gen: 1,
            pending_next_station: None,
            engine_started_at: Instant::now(),
            game_ctx: GameContext::default(),
            context_last_used: HashMap::new(),
            clip_last_used: HashMap::new(),
            listen_base_secs: 0.0,
            listen_session_secs: 0.0,
            last_listen_tick: Instant::now(),
            recent_vinhetas: Vec::new(),
            active_vinheta_clip_idx: None,
            last_any_vinheta_secs: -999.0,
            station_tuned_at_secs: 0.0,
            hooked_this_session: HashSet::new(),
            station_left_at: HashMap::new(),
            heard: crate::rotation::Heard::load(&heard_dir),
            memories: crate::memories::Memories::load(&heard_dir),
            hearing: (PathBuf::new(), 0.0),
            high_speed_since_secs: None,
            rain_since_secs: None,
            driving_since_secs: None,
            forced_next_track: None,
            smart_cfg,
            smart_pool,
            smart_radio_enabled,
            dj_enabled,
            mission_original_sound: true,
            car_voices: false,
            wheel_mode: "quatro".to_string(),
            neighbor_sink: None,
            neighbor_spatial: {
                let c = Arc::new(SpatialControl::new());
                c.set_full(0.0, 0.9, 0.0, 0, 0.0);
                c
            },
            neighbor_key: None,
            neighbor_memory: HashMap::new(),
            neighbor_heard: None,
            neighbor_stop_at: None,
            neighbor_last_cmd: 0.0,
            neighbor_at: None,
            pending_talk: None,
            last_talk: "",
            queued_smart_scene: None,
            chase_escaped_at_secs: -999.0,
            voice_paused_at_secs: None,
            last_smart_scene_secs: -999.0,
            last_smart_reaction_secs: -999.0,
            seen_rare_vehicle_ids: Vec::new(),
            wanted_high_since_secs: None,
            wanted_clear_since_secs: None,
            in_active_chase_scene: false,
            scene_handover_fade: false,
            air_jump: AirJumpTracker::default(),
            last_crash_at_secs: -999.0,
            dj_duck_ramp: None,
            pending_voice_play_at: None,
            last_dialogue_at_secs: -999.0,
            dj_voice_fade_out: None,
            speaker_since_secs: None,
            headphones_since_secs: None,
            recent_smart_tracks: Vec::new(),
            podcast_pending_episode: None,
            vinheta_is_podcast_intro: false,
            vinheta_handover_started: false,
            state_save_dirty: false,
            save_now: false,
            quick_start: false,
            last_state_save_at: Instant::now(),
            voice_gain_cache: HashMap::new(),
        };
        for st in &engine.stations {
            if let Some(names) = engine.persisted.recent_vinhetas.get(&st.id) {
                for fname in names {
                    if let Some(clip) = st.vinhetas.iter().find(|v| {
                        v.track.path.file_name().and_then(|s| s.to_str()) == Some(fname.as_str())
                    }) {
                        push_recent_vinheta(&mut engine.recent_vinhetas, clip.track.path.clone());
                    }
                }
            }
        }
        engine.restore_listener_diary();
        engine.rebuild_radio_clocks();
        engine
    }

    fn effective_radio_track_dur(track: &TrackInfo) -> f64 {
        if track.duration_secs >= 20.0 {
            (track.duration_secs - 0.30).max(10.0)
        } else if track.duration_secs > 1.0 {
            track.duration_secs
        } else {
            200.0
        }
    }

    /// Artistas e faixas tocados por ultimo nesta estacao (sessoes anteriores incluidas), para a
    /// ordem nova nao abrir repetindo o que o jogador acabou de ouvir.
    fn recent_avoid_lists(&self, sidx: usize) -> (Vec<String>, Vec<usize>) {
        let mut avoid_artists = Vec::new();
        let mut avoid_tracks = Vec::new();
        let Some(st) = self.stations.get(sidx) else {
            return (avoid_artists, avoid_tracks);
        };
        if let Some(recent_names) = self.persisted.recent_tracks.get(&st.id) {
            for fname in recent_names {
                if let Some(idx) = st.tracks.iter().position(|t| {
                    t.path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .map(|s| s == fname)
                        .unwrap_or(false)
                }) {
                    avoid_artists.push(primary_artist_key(&st.tracks[idx].artist, idx));
                    avoid_tracks.push(idx);
                }
            }
        }
        (avoid_artists, avoid_tracks)
    }

    /// Fila nova da estacao: nunca ouvidas primeiro, cada musica uma vez (ver `rotation::plan`).
    fn plan_station(&mut self, sidx: usize, avoid_artists: &[String], avoid_tracks: &[usize]) -> Vec<usize> {
        crate::rotation::plan(
            &self.stations[sidx].tracks,
            &self.heard,
            &mut self.rng_state,
            avoid_artists,
            avoid_tracks,
        )
    }

    /// Musica gancho: na PRIMEIRA sintonia da sessao, ou voltando depois de `RETUNE_SECS` fora, a
    /// estacao recomeca com uma conhecida quase do comeco, para prender o jogador logo de cara.
    fn seat_hook_clock_on_first_tune(&mut self, sidx: usize) {
        const RETUNE_SECS: u64 = 720;
        let Some(st) = self.stations.get(sidx) else {
            return;
        };
        if st.mode != StationMode::Radio || !st.shuffle || st.tracks.len() < 2 {
            return;
        }
        let long_away = self
            .station_left_at
            .get(&st.id)
            .is_some_and(|at| at.elapsed().as_secs() >= RETUNE_SECS);
        if !self.hooked_this_session.insert(st.id.clone()) && !long_away {
            return;
        }
        let (avoid_artists, avoid_tracks) = self.recent_avoid_lists(sidx);
        let order = self.plan_station(sidx, &avoid_artists, &avoid_tracks);
        let first_dur = Self::effective_radio_track_dur(&self.stations[sidx].tracks[order[0]]);
        let offset = hook_start_offset(first_dur, self.next_rand());
        let now = Instant::now();
        if let Some(slot) = self.radio_clocks.get_mut(sidx) {
            *slot = Some(RadioClock {
                order,
                cursor: 0,
                track_started_at: now.checked_sub(Duration::from_secs_f64(offset)).unwrap_or(now),
                paused_elapsed: None,
            });
        }
    }

    fn rebuild_radio_clocks(&mut self) {
        let now = Instant::now();
        let count = self.stations.len();
        let mut clocks = Vec::with_capacity(count);
        for sidx in 0..count {
            let (mode, shuffle, n_tracks) = {
                let st = &self.stations[sidx];
                (st.mode, st.shuffle, st.tracks.len())
            };
            if mode != StationMode::Radio || n_tracks == 0 {
                clocks.push(None);
                continue;
            }
            let (order, cursor) = if shuffle && n_tracks > 1 {
                let (avoid_artists, avoid_tracks) = self.recent_avoid_lists(sidx);
                let ord = self.plan_station(sidx, &avoid_artists, &avoid_tracks);
                (ord, 0usize)
            } else {
                let ord: Vec<usize> = (0..n_tracks).collect();
                let cur = (self.next_rand() as usize) % n_tracks;
                (ord, cur)
            };
            let first_dur = Self::effective_radio_track_dur(&self.stations[sidx].tracks[order[cursor]]);
            // Start each FM station at a natural live mid-broadcast offset (12%..55% into a song)
            let frac = 0.12 + ((self.next_rand() % 430) as f64 / 1000.0);
            let init_elapsed = if first_dur > 24.0 { first_dur * frac } else { 0.0 };
            let started = now
                .checked_sub(Duration::from_secs_f64(init_elapsed))
                .unwrap_or(now);
            clocks.push(Some(RadioClock {
                order,
                cursor,
                track_started_at: started,
                paused_elapsed: None,
            }));
        }
        self.radio_clocks = clocks;
    }

    /// Advances station `sidx`'s live radio broadcast clock to `Instant::now()` and returns
    /// `(track_index, current_offset_secs)`.
    fn advance_radio_clock(&mut self, sidx: usize) -> Option<(usize, f64)> {
        let n_tracks = self.stations.get(sidx)?.tracks.len();
        if n_tracks == 0 {
            return None;
        }
        let shuffle = self.stations[sidx].shuffle;
        let now = Instant::now();

        // Extract clock temporarily so we can freely use `self.rng_state` on playlist wrap
        let mut clock = self.radio_clocks.get_mut(sidx)?.take()?;
        if clock.order.is_empty() || clock.order.iter().any(|&i| i >= n_tracks) {
            self.radio_clocks[sidx] = Some(clock);
            self.rebuild_radio_clocks();
            clock = self.radio_clocks.get_mut(sidx)?.take()?;
        }

        if let Some(p_el) = clock.paused_elapsed {
            let tidx = clock.order[clock.cursor % clock.order.len()];
            self.radio_clocks[sidx] = Some(clock);
            return Some((tidx, p_el));
        }

        let mut guard = 0usize;
        loop {
            let cur_track_idx = clock.order[clock.cursor % clock.order.len()];
            let dur = Self::effective_radio_track_dur(&self.stations[sidx].tracks[cur_track_idx]);
            let elapsed = now
                .saturating_duration_since(clock.track_started_at)
                .as_secs_f64();
            if elapsed < dur || guard > n_tracks * 4 + 8 {
                let clamped = if elapsed < dur { elapsed } else { 0.0 };
                if elapsed >= dur {
                    clock.track_started_at = now;
                }
                self.radio_clocks[sidx] = Some(clock);
                return Some((cur_track_idx, clamped));
            }
            // Song finished in the background -> advance to the next song in the station's sequence!
            let step_dur = Duration::from_secs_f64(dur);
            clock.track_started_at = clock
                .track_started_at
                .checked_add(step_dur)
                .unwrap_or(now);
            clock.cursor += 1;
            if clock.cursor >= clock.order.len() {
                clock.cursor = 0;
                if shuffle && n_tracks > 2 {
                    let (avoid_artists, avoid_tracks) =
                        extract_tail_history(&self.stations[sidx].tracks, &clock.order);
                    clock.order = self.plan_station(sidx, &avoid_artists, &avoid_tracks);
                }
            }
            guard += 1;
        }
    }

    fn decode_station_covers(stations: &mut [Station]) -> Vec<Option<RgbaImage>> {
        let mut covers = Vec::with_capacity(stations.len());
        for (idx, st) in stations.iter_mut().enumerate() {
            // Every station up to MAX_TILE_SLOTS gets its own anti-aliased tile card canvas,
            // whether it has a custom cover image or uses the built-in neon equalizer card.
            st.cover_slot = if idx < MAX_TILE_SLOTS { Some(idx) } else { None };
            let img = st
                .cover_path
                .as_ref()
                .and_then(|path| {
                    image::open(path).ok().map(|raw| {
                        raw.resize_exact(TILE_DIM, TILE_DIM, image::imageops::FilterType::Lanczos3)
                            .to_rgba8()
                    })
                })
                .or_else(|| {
                    if st.is_live {
                        crate::live_covers::load(&st.id)
                            .or_else(|| Some(render_live_cover_art(&st.badge, &st.accent)))
                    } else {
                        None
                    }
                });
            covers.push(img);
        }
        covers
    }

    /// Writes clean `236x236` PNG radio-wheel logos into `<scripts_dir>/vicewaves_tiles/tile_<i>.png`
    /// so `vise.gameui.picture_load` always receives a valid <=512px PNG even for 4K/JPG covers.
    fn export_wheel_tiles(
        scripts_dir: &std::path::Path,
        stations: &[Station],
        covers: &[Option<RgbaImage>],
    ) {
        let out_dir = scripts_dir.join("vicewaves_tiles");
        let _ = std::fs::create_dir_all(&out_dir);
        for (idx, st) in stations.iter().enumerate() {
            let custom_cover = if st.cover_path.is_some() || crate::live_covers::has(&st.id) {
                covers.get(idx).and_then(|c| c.as_ref())
            } else {
                None
            };
            let tile = render_wheel_tile(
                custom_cover,
                &st.name,
                &st.subtitle,
                &st.badge,
                &st.accent,
                st.is_live,
            );
            crate::bridge::write_wheel_tile(idx, tile.as_raw());
            let _ = tile.save(out_dir.join(format!("tile_{idx}.png")));
        }
    }

    fn now_secs(&self) -> f64 {
        self.engine_started_at.elapsed().as_secs_f64()
    }

    fn dj_must_stay_quiet(&self) -> bool {
        // Missao em andamento: o locutor nao fala nada ate ela acabar (so musica).
        native_meta::is_mission_active()
            || dialogue_blocks_dj(self.game_ctx.dialogue, self.last_dialogue_at_secs, self.now_secs())
    }

    /// Missao comecou com o locutor no ar: a voz dele some. Acabou: ele ainda espera o mesmo
    /// intervalo de depois de uma conversa antes de poder voltar a falar.
    fn on_mission_change(&mut self, active: bool) {
        let now = self.now_secs();
        self.last_dialogue_at_secs = now;
        if active && self.vinheta_sink.is_some() && self.dj_voice_fade_out.is_none() {
            self.dj_voice_fade_out = Some((now, DIALOGUE_DJ_FADE_OUT_SECS));
        }
    }

    /// Relogio de escuta: so anda com o radio tocando e continua de onde parou na sessao anterior.
    fn listen_now(&self) -> f64 {
        self.listen_base_secs + self.listen_session_secs
    }

    /// Chamado a cada volta do laco de audio. Conta so o tempo com estacao ativa e sem pausa.
    fn advance_listen_clock(&mut self) {
        let dt = self.last_listen_tick.elapsed().as_secs_f64();
        self.last_listen_tick = Instant::now();
        let playing = self.active_station_idx.is_some() && !self.is_effectively_paused();
        // Um salto grande (thread parada, PC suspenso) nao e escuta de verdade.
        if playing && dt > 0.0 && dt < 5.0 {
            self.listen_session_secs += dt;
            self.note_heard(dt);
            self.note_moment(dt);
        }
    }

    /// Momentos fortes do jogo: guarda a musica que toca ou pede a de uma noite parecida. So mexe na
    /// proxima da fila; o que esta tocando segue intacto.
    fn note_moment(&mut self, dt: f64) {
        let scene = crate::memories::Scene {
            hour: self.game_ctx.hour,
            raining: self.game_ctx.rain >= 0.22,
            wanted: self.game_ctx.wanted,
            driving: self.game_ctx.in_vehicle,
            speed_kmh: self.game_ctx.speed_kmh,
        };
        let on_air = self
            .active_station_idx
            .and_then(|i| self.stations.get(i))
            .filter(|s| !s.is_live && s.mode == StationMode::Radio && !self.is_vinheta)
            .zip(self.playing_track.as_ref())
            .map(|(s, (_, t))| crate::memories::OnAir {
                station: &s.id,
                key: crate::rotation::track_key(&t.path),
                // `hearing` vira NaN depois que a musica conta como ouvida (1 minuto).
                heard_secs: if self.hearing.0 != t.path {
                    0.0
                } else if self.hearing.1.is_nan() {
                    60.0
                } else {
                    self.hearing.1
                },
            });
        let _ = self.memories.step(&scene, on_air, dt, unix_now_secs());
    }

    /// Poe a lembranca na vez, sem jogar fora nada da fila.
    fn seat_memory(&mut self, sidx: usize, clock: &mut RadioClock) -> bool {
        let Some(st) = self.stations.get(sidx) else {
            return false;
        };
        let find = |key: u64| st.tracks.iter().position(|t| crate::rotation::track_key(&t.path) == key);
        let Some(tidx) = self
            .memories
            .take_next(&st.id, unix_now_secs(), |k| find(k).is_some())
            .and_then(find)
        else {
            return false;
        };
        clock.bring(tidx)
    }

    /// Conta a musica como ouvida depois de 1 minuto (ou 40% dela). Trocar de estacao procurando o
    /// que ouvir nao gasta a musica.
    fn note_heard(&mut self, dt: f64) {
        let Some((_, track)) = self.playing_track.as_ref().filter(|_| !self.is_vinheta) else {
            return;
        };
        if self.hearing.0 != track.path {
            self.hearing = (track.path.clone(), 0.0);
        }
        self.hearing.1 += dt;
        let need = if track.duration_secs > 0.0 { (track.duration_secs * 0.4).min(60.0) } else { 60.0 };
        if self.hearing.1 >= need {
            self.hearing.1 = f64::NAN;
            let now = self.listen_base_secs + self.listen_session_secs;
            self.heard.mark(&self.hearing.0, now);
        }
    }

    /// Pulada pelo jogador depois de alguns segundos ja foi apresentada: sem isto ela voltaria a
    /// abrir a radio toda vez, por ser das poucas "nunca ouvidas".
    fn note_skipped(&mut self) {
        const SKIP_SECS: f64 = 12.0;
        let current = self.playing_track.as_ref().is_some_and(|(_, t)| t.path == self.hearing.0);
        if current && !self.is_vinheta && self.hearing.1 >= SKIP_SECS {
            self.hearing.1 = f64::NAN;
            let now = self.listen_now();
            self.heard.mark(&self.hearing.0, now);
        }
    }

    /// Recarrega o diario: o relogio de escuta e quando cada vinheta e musica forcada tocou.
    fn restore_listener_diary(&mut self) {
        self.listen_base_secs = self.persisted.listen_secs.max(0.0);
        let now = self.listen_now();
        prune_heard_at(&mut self.persisted.vinheta_heard_at, now);
        let clips = self
            .stations
            .iter()
            .flat_map(|st| st.vinhetas.iter())
            .chain(self.smart_pool.vinhetas.iter());
        for clip in clips {
            let key = clip.track.path.to_string_lossy();
            if let Some(&heard) = self.persisted.vinheta_heard_at.get(key.as_ref()) {
                self.clip_last_used.insert(clip.track.path.clone(), heard);
            }
        }
        self.recent_smart_tracks = self
            .persisted
            .recent_smart_tracks
            .iter()
            .map(PathBuf::from)
            .collect();
    }

    /// Marca no diario que a vinheta tocou agora (vale para a sessao e para as proximas).
    fn remember_vinheta_heard(&mut self, path: &PathBuf) {
        let now = self.listen_now();
        self.clip_last_used.insert(path.clone(), now);
        self.persisted
            .vinheta_heard_at
            .insert(path.to_string_lossy().into_owned(), now);
        prune_heard_at(&mut self.persisted.vinheta_heard_at, now);
        self.mark_state_dirty();
    }

    fn next_rand(&mut self) -> u64 {
        xorshift64(&mut self.rng_state)
    }

    fn record_recent_track(&mut self, sidx: usize, track: &TrackInfo) {
        let Some(st) = self.stations.get(sidx) else {
            return;
        };
        if st.mode != StationMode::Radio {
            return;
        }
        let Some(fname) = track.path.file_name().and_then(|s| s.to_str()) else {
            return;
        };
        let list = self.persisted.recent_tracks.entry(st.id.clone()).or_default();
        list.retain(|item| item != fname);
        list.push(fname.to_string());
        if list.len() > 8 {
            let excess = list.len() - 8;
            list.drain(0..excess);
        }
    }

    fn ensure_audio_device(&mut self) -> bool {
        if self.stream.is_some() && self.stream_handle.is_some() {
            return true;
        }
        self.sink = None;
        self.stream_handle = None;
        self.stream = None;
        match OutputStream::try_default() {
            Ok((stream, handle)) => {
                self.stream = Some(stream);
                self.stream_handle = Some(handle);
                self.last_heartbeat = self
                    .spatial
                    .load_heartbeat()
                    .wrapping_add(self.vinheta_spatial.load_heartbeat());
                self.last_heartbeat_at = Instant::now();
                self.last_error = None;
                true
            }
            Err(e) => {
                self.last_error = Some(format!("Dispositivo de áudio indisponível: {e}"));
                false
            }
        }
    }

    /// Static loudness gain for a DJ voice clip, measured once (BS.1770, first 30 s) and cached.
    fn voice_gain_for(&mut self, path: &std::path::Path) -> Option<f32> {
        if let Some(g) = self.voice_gain_cache.get(path) {
            return *g;
        }
        let g = measure_file_kms(path, 30.0).map(voice_static_gain);
        if self.voice_gain_cache.len() > 512 {
            self.voice_gain_cache.clear();
        }
        self.voice_gain_cache.insert(path.to_path_buf(), g);
        g
    }

    /// Abre o arquivo; se for um MP3 que o decodificador recusa logo no inicio (tipico de rip cortado
    /// no meio do stream: `invalid main_data offset`), tenta de novo pulando os primeiros quadros.
    fn open_decoder_safe(path: &std::path::Path) -> Result<MusicFile, String> {
        let first_err = match crate::decode::open(path, 0) {
            Ok(d) => return Ok(d),
            Err(e) => e,
        };
        let is_mp3 = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("mp3"))
            .unwrap_or(false);
        if is_mp3 {
            if let Ok(head) = read_head(path, MP3_RESYNC_SCAN_BYTES) {
                for off in mp3_frame_offsets(&head, &MP3_RESYNC_FRAMES) {
                    if let Ok(d) = crate::decode::open(path, off) {
                        return Ok(d);
                    }
                }
            }
        }
        Err(first_err)
    }

    fn reset_audio_device(&mut self) {
        self.sink = None;
        self.outgoing_sink = None; // presa na saida antiga: nunca mais tocaria nem terminaria
        self.vinheta_sink = None;
        self.neighbor_sink = None;
        self.neighbor_key = None;
        self.stream_handle = None;
        if let Some(stream) = self.stream.take() {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || drop(stream)));
        }
    }

    /// Detects if Windows/WASAPI stalled or invalidated the CPAL output stream while playback
    /// should be active (no sample callback progress for >= 4s) and transparently rebuilds
    /// the output stream + resumes from the exact playback position.
    fn recover_stalled_audio_if_needed(&mut self) -> bool {
        let hb = self
            .spatial
            .load_heartbeat()
            .wrapping_add(self.vinheta_spatial.load_heartbeat());
        if hb != self.last_heartbeat {
            self.last_heartbeat = hb;
            self.last_heartbeat_at = Instant::now();
            return false;
        }
        // A placa sumiu bem na troca de faixa (fone Bluetooth/USB desligado): nao ha sink nem saida.
        // Antes isso contava como "sem musica" e a radio ficava muda ate escolher outra estacao.
        let device_lost = self.stream.is_none()
            && self.sink.is_none()
            && self.active_station_idx.is_some()
            && !self.is_effectively_paused();
        if !device_lost
            && (self.sink.is_none() || self.sink.as_ref().map(|s| s.is_paused()).unwrap_or(true))
        {
            // Paused / no music sink: the callback is legitimately silent. Keep the stall timer
            // fresh so un-pausing (menu, leaving/entering a car via `SetDuck`) is never mistaken
            // for a WASAPI stall that tears down and rebuilds the output device.
            self.last_heartbeat_at = Instant::now();
            return false;
        }
        if self.last_heartbeat_at.elapsed() < Duration::from_secs(4) {
            return false;
        }
        self.last_heartbeat_at = Instant::now();

        let Some(sidx) = self.active_station_idx else {
            return false;
        };
        if self.stations.get(sidx).map(|s| s.is_live).unwrap_or(false) {
            // Radio ao vivo nao tem faixa para retomar: reabre a saida e reconecta.
            self.reset_audio_device();
            return self.play_live_station(sidx, false);
        }
        let (mode, track) = {
            let Some(st) = self.stations.get(sidx) else {
                return false;
            };
            let tr = if self.is_vinheta && !st.vinhetas.is_empty() {
                let v_idx = self
                    .active_vinheta_clip_idx
                    .filter(|&i| i < st.vinhetas.len())
                    .unwrap_or_else(|| {
                        if self.vinheta_index == 0 {
                            st.vinhetas.len() - 1
                        } else {
                            (self.vinheta_index - 1) % st.vinhetas.len()
                        }
                    });
                st.vinhetas[v_idx].track.clone()
            } else if let Some((_, t)) = &self.playing_track {
                t.clone()
            } else if let Some(t) = st.tracks.get(self.track_index) {
                t.clone()
            } else {
                return false;
            };
            (st.mode, tr)
        };

        let resume_pos = self.current_elapsed();
        self.reset_audio_device();
        self.club_pick_origin = self.playing_track.as_ref().filter(|_| !self.is_vinheta).map(|(o, _)| o.clone());
        self.play_track_info(&track, resume_pos, self.is_vinheta, false, mode == StationMode::Radio)
    }

    fn effective_volume(&self) -> f32 {
        effective_volume_for(self.volume) * self.wheel_volume.powf(1.15)
    }

    fn apply_volume(&self) {
        let eff = self.effective_volume();
        if let Some(sink) = &self.sink {
            sink.set_volume(eff);
        }
        if let Some(os) = &self.outgoing_sink {
            os.set_volume(eff);
        }
        if let Some(v_sink) = &self.vinheta_sink {
            v_sink.set_volume(eff);
        }
        if let Some(n_sink) = &self.neighbor_sink {
            n_sink.set_volume(eff);
        }
    }

    /// Estacao e musica do carro vizinho. O mesmo carro guarda a escolha; nunca a estacao
    /// que o jogador esta ouvindo (soaria como eco).
    fn neighbor_pick(&mut self, key: &str) -> Option<(usize, usize)> {
        if let Some(&(si, ti)) = self.neighbor_memory.get(key) {
            if self.stations.get(si).map(|s| ti < s.tracks.len()).unwrap_or(false)
                && Some(si) != self.active_station_idx
            {
                return Some((si, ti));
            }
        }
        let cands: Vec<usize> = self
            .stations
            .iter()
            .enumerate()
            .filter(|(i, s)| {
                s.mode == StationMode::Radio && !s.club && !s.is_live && !s.tracks.is_empty() && Some(*i) != self.active_station_idx
            })
            .map(|(i, _)| i)
            .collect();
        if cands.is_empty() {
            return None;
        }
        // So radio que esta na roda: e a unica que da para continuar quando o jogador pega o carro.
        let wheel: Vec<usize> = cands.iter().copied().filter(|&i| self.wheel_slots.contains(&self.stations[i].id)).collect();
        let cands = if wheel.is_empty() { cands } else { wheel };
        // O som do lugar quase sempre; de vez em quando, qualquer um.
        let local: Vec<usize> = match self.neighbor_at {
            Some((x, y)) if xorshift64(&mut self.rng_state) % 100 < crate::regions::LOCAL_SHARE => crate::regions::taste(x, y)
                .iter()
                .filter_map(|id| cands.iter().copied().find(|&i| self.stations[i].id == *id))
                .collect(),
            _ => Vec::new(),
        };
        let from = if local.is_empty() { &cands } else { &local };
        let si = from[(xorshift64(&mut self.rng_state) % from.len() as u64) as usize];
        let ti = (xorshift64(&mut self.rng_state) % self.stations[si].tracks.len() as u64) as usize;
        if self.neighbor_memory.len() > 64 {
            self.neighbor_memory.clear();
        }
        self.neighbor_memory.insert(key.to_string(), (si, ti));
        Some((si, ti))
    }

    /// Fixa a radio de um carro (o que o jogador ja dirigiu continua na que ele deixou).
    fn neighbor_fix(&mut self, key: &str, station: Option<&str>) {
        if let Some(si) = station.and_then(|id| self.stations.iter().position(|s| s.id == id)) {
            if self.neighbor_memory.get(key).map(|m| m.0) != Some(si) {
                self.neighbor_memory.insert(key.to_string(), (si, 0));
            }
        }
    }

    fn neighbor_start(&mut self, key: &str) {
        let Some((si, mut ti)) = self.neighbor_pick(key) else {
            return;
        };
        // No ar de verdade: a mesma musica, no mesmo ponto, que vai tocar se ele entrar no carro.
        let mut at = 0.0;
        if let Some((live, pos)) = self.advance_radio_clock(si) {
            (ti, at) = (live, pos);
        }
        let track = self.stations[si].tracks[ti].clone();
        let Ok(mut dec) = Self::open_decoder_safe(&track.path) else {
            return;
        };
        if !self.ensure_audio_device() {
            return;
        }
        let dur = if track.duration_secs > 1.0 { track.duration_secs } else { 180.0 };
        if at > 0.5 && at < dur - 1.0 {
            let _ = dec.jump(at);
        }
        let Some(sink) = self.stream_handle.as_ref().and_then(|h| Sink::try_new(h).ok()) else {
            return;
        };
        let (pan, muffle, gain, mode, _) = self.neighbor_spatial.load_full();
        let floor = if mode == 6 { 0.0 } else { 0.6 };
        self.neighbor_spatial.set_full(pan, muffle.max(floor), gain, mode, 0.0);
        let src = SpatialSource::new(
            dec.convert_samples::<f32>(),
            Arc::clone(&self.neighbor_spatial),
            0.0,
            dur,
            true,
        );
        sink.append(src);
        sink.set_volume(self.effective_volume());
        sink.play();
        self.neighbor_sink = Some(sink);
        self.neighbor_key = Some(key.to_string());
        self.neighbor_stop_at = None;
        self.neighbor_heard = Some((si, self.now_secs()));
        crate::carros::set_playing(key, &self.stations[si].id);
    }

    /// Fim de musica, parada suave e trava de seguranca (sem comando do luau = silencio).
    fn tick_neighbor(&mut self) {
        let now = self.now_secs();
        if let Some(t) = self.neighbor_stop_at {
            if now >= t {
                self.neighbor_sink = None;
                self.neighbor_key = None;
                self.neighbor_stop_at = None;
            }
            return;
        }
        if self.neighbor_sink.is_none() {
            return;
        }
        if now - self.neighbor_last_cmd > 0.8 {
            let (pan, muffle, _, mode, _) = self.neighbor_spatial.load_full();
            self.neighbor_spatial.set_full(pan, muffle, 0.0, mode, 0.0);
        }
        if self.neighbor_sink.as_ref().map(|s| s.empty()).unwrap_or(false) {
            if let Some(key) = self.neighbor_key.clone() {
                self.neighbor_sink = None;
                self.neighbor_start(&key);
            }
        }
    }

    /// Ganho do "engasgo" da batida (1.0 = normal).
    fn sync_spatial_controls(&self) {
        let menu_gain = if self.menu_duck_active { 0.42 } else { 1.0 };
        let eff_muffle = if self.menu_duck_active {
            self.last_muffle.max(0.45)
        } else {
            self.last_muffle
        };
        let main_gain = self.duck * self.music_dj_duck * menu_gain;
        let is_podcast = self
            .active_station_idx
            .and_then(|i| self.stations.get(i))
            .map(|s| s.mode == StationMode::Podcast)
            .unwrap_or(false);
        let eff_fm = if is_podcast { 0.0 } else { self.last_fm_static };
        self.spatial.set_full(
            self.last_pan,
            eff_muffle,
            main_gain,
            self.last_acoustic_mode,
            self.last_reverb,
        );
        self.spatial
            .set_native_filters(self.last_native_lpf, self.last_native_hpf);
        self.spatial.set_fm_static(eff_fm);
        let (rattle, wind) = (if is_podcast { 0.0 } else { self.last_wear.0 }, self.last_wear.1);
        self.spatial.set_car_wear(rattle, wind);
        self.outgoing_spatial.set_car_wear(rattle, wind);
        self.vinheta_spatial.set_car_wear(0.0, wind);
        self.spatial.set_native_eq(self.last_eq);
        self.spatial.set_native_q(self.last_native_q);
        self.outgoing_spatial.set_full(
            self.last_pan,
            eff_muffle,
            main_gain,
            self.last_acoustic_mode,
            self.last_reverb,
        );
        self.outgoing_spatial
            .set_native_filters(self.last_native_lpf, self.last_native_hpf);
        self.outgoing_spatial.set_fm_static(eff_fm);
        self.outgoing_spatial.set_native_eq(self.last_eq);
        self.outgoing_spatial.set_native_q(self.last_native_q);
        self.vinheta_spatial.set_full(
            self.last_pan,
            eff_muffle,
            // No extra voice boost here: the +1 dB voice bias is already in the pre-measured
            // static gain (`VOICE_BIAS_DB`). The old `* 1.12` would double it in game.
            self.duck.clamp(0.0, 1.65) * self.dj_voice_fade_gain() * menu_gain,
            self.last_acoustic_mode,
            self.last_reverb,
        );
        self.vinheta_spatial
            .set_native_filters(self.last_native_lpf, self.last_native_hpf);
        self.vinheta_spatial.set_fm_static(eff_fm);
        self.vinheta_spatial.set_native_eq(self.last_eq);
        self.vinheta_spatial.set_native_q(self.last_native_q);
        let vp = if self.vinheta_sink.is_some()
            && self.pending_voice_play_at.is_none()
            && !self.is_in_club_playback()
        {
            self.dj_voice_fade_gain()
        } else {
            0.0
        };
        self.spatial.set_vocal_pocket(vp);
        self.outgoing_spatial.set_vocal_pocket(vp);
        self.vinheta_spatial.set_vocal_pocket(0.0);
        if self.vinheta_sink.is_none() {
            self.vinheta_spatial.set_voice_env(0.0);
        }
    }

    fn clear_vinheta(&mut self) {
        self.vinheta_sink = None;
        self.vinheta_duration = 0.0;
        self.vinheta_title.clear();
        self.active_vinheta_clip_idx = None;
        self.is_vinheta = false;
        self.waiting_next_track_for_vinheta = false;
        self.vinheta_is_podcast_intro = false;
        self.vinheta_handover_started = false;
        self.scene_handover_fade = false;
        self.music_dj_duck = 1.0;
        self.dj_duck_ramp = None;
        self.pending_voice_play_at = None;
        self.dj_voice_fade_out = None;
        self.vinheta_spatial.set_voice_env(0.0);
        self.sync_spatial_controls();
    }

    /// Transforma a vinheta que acabou de comecar numa fala por cima da musica, como locutor:
    /// a musica desce devagar ate `VOICE_OVER_DUCK_LEVEL` e a voz so entra depois do pre-roll.
    /// A volta da musica fica com a subida lenta do envelope (`smooth_gain_step`).
    fn soften_voice_entry(&mut self) {
        let now = self.now_secs();
        let target = self.music_dj_duck.max(VOICE_OVER_DUCK_LEVEL);
        self.music_dj_duck = 1.0;
        self.dj_duck_ramp = Some((1.0, target, now, VOICE_OVER_FADE_SECS));
        if let Some(v_sink) = &self.vinheta_sink {
            v_sink.pause();
        }
        self.pending_voice_play_at = Some(now + VOICE_OVER_PREROLL_SECS);
        self.sync_spatial_controls();
    }

    /// 1.0 normalmente; cai ate 0 enquanto a voz do DJ some por causa de um dialogo do jogo.
    fn dj_voice_fade_gain(&self) -> f32 {
        match self.dj_voice_fade_out {
            Some((start, dur)) if dur > 0.0 => {
                1.0 - smoothstep01(((self.now_secs() - start) / dur) as f32)
            }
            Some(_) => 0.0,
            None => 1.0,
        }
    }

    /// Roda a cada volta do laco: anda a descida da musica e solta a voz na hora certa.
    fn tick_voice_entry(&mut self) {
        if self.vinheta_sink.is_none() {
            self.dj_duck_ramp = None;
            self.pending_voice_play_at = None;
            self.dj_voice_fade_out = None;
            return;
        }
        let now = self.now_secs();
        if let Some((start, dur)) = self.dj_voice_fade_out {
            self.sync_spatial_controls();
            if now - start >= dur {
                // Encerra a fala: o laco normal ve a vinheta vazia e segue a musica como sempre.
                self.pending_voice_play_at = None;
                self.dj_duck_ramp = None;
                if let Some(v_sink) = &self.vinheta_sink {
                    v_sink.stop();
                }
                self.dj_voice_fade_out = None;
            }
            return;
        }
        if let Some((from, to, start, dur)) = self.dj_duck_ramp {
            let t = if dur <= 0.0 { 1.0 } else { ((now - start) / dur) as f32 };
            self.music_dj_duck = from + (to - from) * smoothstep01(t);
            if t >= 1.0 {
                self.dj_duck_ramp = None;
            }
            self.sync_spatial_controls();
        }
        if let Some(at) = self.pending_voice_play_at {
            if now >= at && !self.user_paused && !self.auto_paused {
                if let Some(v_sink) = &self.vinheta_sink {
                    v_sink.play();
                }
                self.pending_voice_play_at = None;
            }
        }
    }

    fn is_in_club_playback(&self) -> bool {
        let active_is_club_station = self
            .active_station_idx
            .and_then(|i| self.stations.get(i))
            .map(|s| s.club || s.id.eq_ignore_ascii_case("09_Balada_VIP"))
            .unwrap_or(false);
        active_is_club_station
            || self.game_ctx.speaker_active
            || !allow_vinhetas_for_mode(self.game_ctx.in_club, self.last_acoustic_mode)
    }

    /// Luzes e teloes seguem a musica que esta no ar: a paleta vem da estacao da boate, e o tema
    /// (Miku, funk) do arquivo e da estacao de onde ele veio.
    fn sync_club_visuals(&mut self) {
        let active_id = self
            .active_station_idx
            .and_then(|i| self.stations.get(i))
            .map(|s| s.id.clone())
            .unwrap_or_default();
        native_meta::set_club_station_vibe(classify_club_station_vibe(&active_id));
        // Radio ao vivo nao tem arquivo: vale o titulo que ela transmite.
        let (origin, title, artist, fname) = match &self.playing_track {
            Some((origin, t)) => (
                origin.clone(),
                t.title.clone(),
                t.artist.clone(),
                t.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
            ),
            None => (active_id.clone(), self.current_title.clone(), self.current_artist.clone(), String::new()),
        };
        native_meta::set_club_video_cue(classify_club_video_cue(&origin, &title, &artist, &fname));
        let club_key = format!("{active_id}|{title}");
        if !title.is_empty() && club_key != self.last_club_track_key {
            self.last_club_track_key = club_key;
            native_meta::notify_club_track_changed();
        }
    }

    /// Auto-DJ: `(mixa o fim da musica, pode cortar em 2:50)`. Podcast nunca mixa. Caixinha, casa e
    /// carro parado tocam a musica inteira; o corte e so da pista e da estacao Balada.
    fn auto_dj_rules(&self) -> (bool, bool) {
        let Some(st) = self.active_station_idx.and_then(|i| self.stations.get(i)) else {
            return (false, false);
        };
        auto_dj_rules_for(
            st.mode,
            self.is_in_club_playback(),
            self.game_ctx.in_club
                || self.last_acoustic_mode == 1
                || st.club
                || st.id.eq_ignore_ascii_case("09_Balada_VIP"),
        )
    }

    fn is_dance_nightclub_mode(&self) -> bool {
        if !(self.game_ctx.in_club || self.last_acoustic_mode == 1) {
            return false;
        }
        self.active_station_idx
            .and_then(|i| self.stations.get(i))
            .map(|s| is_dance_nightclub_station_id(&s.id))
            .unwrap_or(false)
    }

    fn refill_club_bags_if_needed(&mut self, want_funk: bool) {
        if want_funk && self.club_funk_bag.is_empty() {
            let mut items = Vec::new();
            for (sidx, st) in self.stations.iter().enumerate() {
                for (tidx, tr) in st.tracks.iter().enumerate() {
                    if tr.duration_secs > 0.0 && tr.duration_secs < 45.0 {
                        continue;
                    }
                    let fname = tr.path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    if is_club_funk_track(&st.id, &tr.title, &tr.artist, fname) {
                        items.push((sidx, tidx));
                    }
                }
            }
            shuffle_pairs_avoiding(&mut items, &mut self.rng_state, self.club_last_picked);
            self.club_funk_bag = items;
        } else if !want_funk && self.club_intl_bag.is_empty() {
            let mut items = Vec::new();
            for (sidx, st) in self.stations.iter().enumerate() {
                for (tidx, tr) in st.tracks.iter().enumerate() {
                    let fname = tr.path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    if is_club_intl_hit_track(&st.id, &tr.title, &tr.artist, fname, tr.duration_secs) {
                        items.push((sidx, tidx));
                    }
                }
            }
            shuffle_pairs_avoiding(&mut items, &mut self.rng_state, self.club_last_picked);
            self.club_intl_bag = items;
        }
    }

    fn pick_next_club_2x2_track(&mut self) -> Option<(usize, usize)> {
        let want_funk = (self.club_set_slot % 4) >= 2;
        self.refill_club_bags_if_needed(want_funk);
        let mut pick = if want_funk {
            self.club_funk_bag.pop()
        } else {
            self.club_intl_bag.pop()
        };
        if pick.is_none() {
            self.refill_club_bags_if_needed(!want_funk);
            pick = if want_funk {
                self.club_intl_bag.pop()
            } else {
                self.club_funk_bag.pop()
            };
        }
        if let Some(p) = pick {
            self.club_set_slot = (self.club_set_slot + 1) % 4;
            self.club_last_picked = Some(p);
        }
        pick
    }

    fn cancel_active_vinheta_for_club(&mut self) {
        if self.vinheta_sink.is_some() || self.is_vinheta || self.waiting_next_track_for_vinheta {
            let need_track = self.sink.is_none() || self.waiting_next_track_for_vinheta;
            self.forced_next_track = None;
            self.podcast_pending_episode = None;
            self.clear_vinheta();
            if need_track && self.active_station_idx.is_some() && self.sink.is_none() {
                self.step_track(true, false);
            }
        }
    }

    fn start_vinheta_clip(&mut self, sidx: usize, clip_idx: usize, duck_level: f32) -> bool {
        if !self.dj_enabled {
            return false;
        }
        if self.is_in_club_playback() {
            return false;
        }
        let Some(clip) = self
            .stations
            .get(sidx)
            .and_then(|s| s.vinhetas.get(clip_idx))
            .cloned()
        else {
            return false;
        };
        if !self.ensure_audio_device() {
            return false;
        }

        let st_id = self.stations[sidx].id.clone();
        let st_mode = self.stations[sidx].mode;
        let vinheta_count = self.stations[sidx].vinhetas.len().max(1);
        self.vinheta_index = (clip_idx + 1) % vinheta_count;
        self.songs_since_vinheta = 0;
        self.vinheta_triggered_for_track = true;

        let Ok(decoder) = Self::open_decoder_safe(&clip.track.path) else {
            return false;
        };

        let known_dur = if clip.track.duration_secs > 0.5 {
            clip.track.duration_secs
        } else {
            decoder
                .total_duration()
                .map(|d| d.as_secs_f64())
                .filter(|&d| d > 0.5)
                .unwrap_or(4.0)
        };

        let v_sink = match self.stream_handle.as_ref().and_then(|h| Sink::try_new(h).ok()) {
            Some(s) => s,
            None => {
                self.reset_audio_device();
                if !self.ensure_audio_device() {
                    return false;
                }
                match self.stream_handle.as_ref().map(Sink::try_new) {
                    Some(Ok(s)) => s,
                    _ => return false,
                }
            }
        };

        let voice_gain = self.voice_gain_for(&clip.track.path);
        let spatial_v = SpatialSource::new(
            decoder.convert_samples::<f32>(),
            Arc::clone(&self.vinheta_spatial),
            0.0,
            known_dur,
            false,
        )
        .with_static_gain(voice_gain);
        v_sink.append(spatial_v);
        v_sink.set_volume(self.effective_volume());
        if self.is_effectively_paused() {
            v_sink.pause();
        } else {
            v_sink.play();
        }

        self.last_any_vinheta_secs = self.now_secs();
        let listen_now = self.listen_now();
        for &ctx in &clip.contexts {
            if !matches!(
                ctx,
                VinhetaContext::General
                    | VinhetaContext::PodcastIntro
                    | VinhetaContext::PodcastOutro
            ) {
                self.context_last_used.insert(ctx, listen_now);
            }
        }
        self.remember_vinheta_heard(&clip.track.path);
        push_recent_vinheta(&mut self.recent_vinhetas, clip.track.path.clone());
        if let Some(fname) = clip.track.path.file_name().and_then(|s| s.to_str()) {
            let fname_owned = fname.to_string();
            let list = self.persisted.recent_vinhetas.entry(st_id.clone()).or_default();
            list.retain(|item| item != &fname_owned);
            list.push(fname_owned);
            if vinheta_count > 1 && list.len() >= vinheta_count {
                let last_name = list.pop();
                list.clear();
                if let Some(last) = last_name {
                    list.push(last);
                }
                if let Some(st) = self.stations.get(sidx) {
                    self.recent_vinhetas.retain(|p| {
                        p == &clip.track.path || !st.vinhetas.iter().any(|v| v.track.path == *p)
                    });
                }
            } else {
                let max_keep = vinheta_count.saturating_sub(1).clamp(1, 32);
                if list.len() > max_keep {
                    let excess = list.len() - max_keep;
                    list.drain(0..excess);
                }
            }
            self.mark_state_dirty();
        }

        self.forced_next_track = None;
        if st_mode == StationMode::Radio {
            if let Some(q) = clip.target_track_query.as_deref() {
                if let Some((target_sidx, target_tidx)) =
                    resolve_track_query_candidates(&self.stations, &st_id, q)
                {
                    self.forced_next_track = Some(ForcedNextTrack::Station(target_sidx, target_tidx));
                }
            }
        }

        self.vinheta_sink = Some(v_sink);
        self.vinheta_duration = known_dur;
        self.active_vinheta_clip_idx = Some(clip_idx);
        self.vinheta_is_podcast_intro = false;
        self.vinheta_handover_started = false;
        self.vinheta_title = if st_mode == StationMode::Podcast {
            format!("[Abertura] {}", clip.track.title)
        } else {
            format!("[Locução] {}", clip.track.title)
        };
        self.music_dj_duck = duck_level;
        self.sync_spatial_controls();
        true
    }

    fn resolve_smart_track(&mut self, race: bool) -> Option<ForcedNextTrack> {
        let mut pool: Vec<TrackInfo> = if race {
            self.smart_pool.race_tracks.clone()
        } else {
            self.smart_pool.chase_tracks.clone()
        };
        // A pasta propria (_smart\fuga ou _smart\corrida) manda: se tem musica la, so ela toca.
        let queries: &[String] = if !pool.is_empty() {
            &[]
        } else if race {
            &self.smart_cfg.race_track_queries
        } else {
            &self.smart_cfg.chase_track_queries
        };
        for st in &self.stations {
            if st.mode != StationMode::Radio || st.club {
                continue;
            }
            for tr in &st.tracks {
                if queries.iter().any(|q| {
                    let ql = q.to_lowercase();
                    !ql.is_empty()
                        && (tr.title.to_lowercase().contains(&ql)
                            || tr.artist.to_lowercase().contains(&ql)
                            || tr
                                .path
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .map(|s| s.to_lowercase().contains(&ql))
                                .unwrap_or(false))
                }) && !pool.iter().any(|p| p.path == tr.path)
                {
                    pool.push(tr.clone());
                }
            }
        }
        if pool.is_empty() {
            return None;
        }
        let unplayed: Vec<TrackInfo> = pool
            .iter()
            .filter(|t| !self.recent_smart_tracks.contains(&t.path))
            .cloned()
            .collect();
        let candidates = if !unplayed.is_empty() {
            unplayed
        } else {
            self.recent_smart_tracks.clear();
            pool
        };
        let pick = (self.next_rand() as usize) % candidates.len();
        let chosen = candidates[pick].clone();
        self.recent_smart_tracks.push(chosen.path.clone());
        if self.recent_smart_tracks.len() > 24 {
            let excess = self.recent_smart_tracks.len() - 24;
            self.recent_smart_tracks.drain(0..excess);
        }
        // Lembra entre sessoes: a primeira perseguicao do dia nao repete a ultima de ontem.
        self.persisted.recent_smart_tracks = self
            .recent_smart_tracks
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        self.mark_state_dirty();
        Some(ForcedNextTrack::External(chosen))
    }

    fn start_smart_vinheta(
        &mut self,
        target_ctx: VinhetaContext,
        duck_level: f32,
        next_track: Option<ForcedNextTrack>,
    ) -> bool {
        // Radio desligado, pausado (a pe, menu) ou no volume zero: o DJ nunca fala do nada.
        if self.active_station_idx.is_none()
            || self.is_effectively_paused()
            || self.volume <= 0.001
            || self.dj_must_stay_quiet()
            || !self.dj_enabled
        {
            return false;
        }
        if self.is_in_club_playback() || self.vinheta_sink.is_some() || !self.ensure_audio_device() {
            return false;
        }
        let now = self.now_secs();
        let listen_now = self.listen_now();
        // Broadcast FM v2 strict station identity isolation:
        // 1) Always prefer the active station's OWN vinhetas first.
        // 2) Only allow `_smart` generic fallback when the station is NOT isolated
        //    (blocks friend's radios 12_MPBrazil / 16_Samba_e_Pagode, Podcasts, Classical,
        //    Focus, `.exclusive` markers, and curated casts with >= 8 vinhetas).
        let mut matching: Vec<&VinhetaClip> = Vec::new();
        let mut allow_smart_fallback = false;
        if let Some(sidx) = self.active_station_idx {
            if let Some(st) = self.stations.get(sidx) {
                matching = st
                    .vinhetas
                    .iter()
                    .filter(|c| {
                        c.contexts.contains(&target_ctx)
                            && !is_vinheta_clip_on_cooldown(c, &self.clip_last_used, listen_now)
                    })
                    .collect();
                allow_smart_fallback = !station_isolates_dj_cast(&self.stations_dir, st);
            }
        }
        if matching.is_empty() && allow_smart_fallback {
            matching = self
                .smart_pool
                .vinhetas
                .iter()
                .filter(|c| {
                    c.contexts.contains(&target_ctx)
                        && !is_vinheta_clip_on_cooldown(c, &self.clip_last_used, listen_now)
                })
                .collect();
        }
        if matching.is_empty() {
            return false;
        }
        let unplayed: Vec<&VinhetaClip> = matching
            .iter()
            .copied()
            .filter(|c| !self.recent_vinhetas.contains(&c.track.path))
            .collect();
        let pool = if !unplayed.is_empty() { unplayed } else { matching };
        let mut tmp_rng = self.rng_state;
        let pick_idx = (xorshift64(&mut tmp_rng) as usize) % pool.len();
        let clip = pool[pick_idx].clone();
        self.rng_state = tmp_rng;

        let Ok(decoder) = Self::open_decoder_safe(&clip.track.path) else {
            return false;
        };
        let known_dur = if clip.track.duration_secs > 0.5 {
            clip.track.duration_secs
        } else {
            decoder
                .total_duration()
                .map(|d| d.as_secs_f64())
                .filter(|&d| d > 0.5)
                .unwrap_or(4.0)
        };
        let Some(handle) = self.stream_handle.as_ref() else {
            return false;
        };
        let Ok(v_sink) = Sink::try_new(handle) else {
            return false;
        };
        let voice_gain = self.voice_gain_for(&clip.track.path);
        let spatial_v = SpatialSource::new(
            decoder.convert_samples::<f32>(),
            Arc::clone(&self.vinheta_spatial),
            0.0,
            known_dur,
            false,
        )
        .with_static_gain(voice_gain);
        v_sink.append(spatial_v);
        v_sink.set_volume(self.effective_volume());
        if self.is_effectively_paused() {
            v_sink.pause();
        } else {
            v_sink.play();
        }

        self.last_any_vinheta_secs = now;
        self.context_last_used.insert(target_ctx, listen_now);
        self.remember_vinheta_heard(&clip.track.path);
        push_recent_vinheta(&mut self.recent_vinhetas, clip.track.path.clone());
        self.vinheta_triggered_for_track = true;
        self.songs_since_vinheta = 0;

        self.vinheta_sink = Some(v_sink);
        self.vinheta_duration = known_dur;
        self.active_vinheta_clip_idx = None;
        self.vinheta_is_podcast_intro = false;
        self.vinheta_handover_started = false;
        self.vinheta_title = format!("[DJ Ao Vivo] {}", clip.track.title);
        self.music_dj_duck = duck_level;
        self.forced_next_track = next_track;
        self.waiting_next_track_for_vinheta = self.forced_next_track.is_some();
        self.soften_voice_entry();
        true
    }

    /// Boletim do tempo por cima da musica, com as mesmas regras de silencio do DJ.
    fn start_forecast(&mut self, sidx: usize, topic: &str) -> bool {
        if self.dj_must_stay_quiet()
            || !self.dj_enabled
            || self.volume <= 0.001
            || self.game_ctx.wanted > 0
            || self.stations.get(sidx).is_none_or(|st| refuses_bulletin(&self.stations_dir, st))
            || !self.ensure_audio_device()
        {
            return false;
        }
        let roll = xorshift64(&mut self.rng_state);
        let Some((path, name)) = crate::forecast::pick(&self.stations_dir, topic, roll, self.last_talk) else {
            self.pending_talk = None; // assunto sem fala ou disco cheio: nao fica tentando
            return false;
        };
        let (Ok(decoder), Some(handle)) = (Self::open_decoder_safe(&path), self.stream_handle.as_ref()) else {
            return false;
        };
        let known_dur = decoder.total_duration().map(|d| d.as_secs_f64()).filter(|&d| d > 0.5).unwrap_or(7.0);
        let Ok(v_sink) = Sink::try_new(handle) else {
            return false;
        };
        let voice_gain = self.voice_gain_for(&path);
        v_sink.append(
            SpatialSource::new(decoder.convert_samples::<f32>(), Arc::clone(&self.vinheta_spatial), 0.0, known_dur, false)
                .with_static_gain(voice_gain),
        );
        v_sink.set_volume(self.effective_volume());
        v_sink.play();
        self.last_talk = name;
        self.last_any_vinheta_secs = self.now_secs();
        self.vinheta_triggered_for_track = true;
        self.songs_since_vinheta = 0;
        self.vinheta_sink = Some(v_sink);
        self.vinheta_duration = known_dur;
        self.active_vinheta_clip_idx = None;
        self.vinheta_is_podcast_intro = false;
        self.vinheta_handover_started = false;
        self.vinheta_title = "[Boletim do tempo]".to_string();
        self.music_dj_duck = 0.26;
        self.forced_next_track = None;
        self.waiting_next_track_for_vinheta = false;
        self.soften_voice_entry();
        true
    }

    fn start_radio_vinheta_contextual(&mut self, sidx: usize, require_specific: bool, duck_level: f32) -> bool {
        if self.dj_must_stay_quiet() {
            return false;
        }
        let mut tmp_rng = self.rng_state;
        let now = self.listen_now();
        let picked = self.stations.get(sidx).and_then(|st| {
            let station_recent: Vec<PathBuf> = self
                .recent_vinhetas
                .iter()
                .filter(|p| st.vinhetas.iter().any(|v| &v.track.path == *p))
                .cloned()
                .collect();
            select_radio_vinheta_idx_with_cooldown(
                &st.vinhetas,
                &self.game_ctx,
                &self.context_last_used,
                &self.clip_last_used,
                &station_recent,
                now,
                require_specific,
                &mut tmp_rng,
            )
        });
        self.rng_state = tmp_rng;
        let Some(clip_idx) = picked else {
            if !require_specific {
                self.vinheta_triggered_for_track = true;
                self.songs_since_vinheta = 0;
            }
            return false;
        };
        self.start_vinheta_clip(sidx, clip_idx, duck_level)
    }

    fn update_dynamic_vinheta(&mut self) -> bool {
        let Some(sidx) = self.active_station_idx else {
            return false;
        };
        if self.is_effectively_paused() {
            return false;
        }
        if self.is_in_club_playback() {
            if self.vinheta_sink.is_some() || self.is_vinheta || self.waiting_next_track_for_vinheta {
                self.cancel_active_vinheta_for_club();
                return true;
            }
            return false;
        }

        if self.vinheta_sink.as_ref().map(|s| s.empty()).unwrap_or(false) {
            let need_next = self.waiting_next_track_for_vinheta;
            let pending_pod = self.podcast_pending_episode.take();
            self.clear_vinheta();
            if let Some((ep_idx, ep_pos)) = pending_pod {
                if let Some(ep_track) = self.stations.get(sidx).and_then(|s| s.tracks.get(ep_idx)).cloned() {
                    self.track_index = ep_idx;
                    self.user_paused = false;
                    let _ = self.play_track_info(&ep_track, ep_pos, false, false, false);
                    self.save_current_progress();
                }
            } else if need_next {
                self.step_track(true, false);
            }
            return true;
        }

        if self.waiting_next_track_for_vinheta && self.vinheta_sink.is_some() {
            let v_rem = (self.vinheta_duration - self.vinheta_spatial.load_pos()).max(0.0);
            let intro_lead = if self.vinheta_is_podcast_intro {
                compute_podcast_intro_lead(self.vinheta_duration)
            } else {
                compute_vinheta_timings(self.current_duration, self.vinheta_duration).1
            };
            // Troca no meio da musica (perseguicao, musica anunciada): a musica atual some
            // devagar por baixo da voz do DJ, em vez de ser cortada no meio.
            if self.forced_next_track.is_some()
                && !self.scene_handover_fade
                && self.pending_voice_play_at.is_none()
                && v_rem <= intro_lead + SCENE_HANDOVER_FADE_SECS
            {
                self.scene_handover_fade = true;
                let now = self.now_secs();
                let dur = (v_rem - intro_lead).clamp(0.3, SCENE_HANDOVER_FADE_SECS);
                self.dj_duck_ramp = Some((self.music_dj_duck, 0.0, now, dur));
            }
            if v_rem <= intro_lead {
                self.waiting_next_track_for_vinheta = false;
                self.is_vinheta = false;
                if let Some((ep_idx, ep_pos)) = self.podcast_pending_episode.take() {
                    if let Some(ep_track) = self.stations.get(sidx).and_then(|s| s.tracks.get(ep_idx)).cloned() {
                        self.track_index = ep_idx;
                        self.user_paused = false;
                        self.music_dj_duck = 0.72;
                        self.sync_spatial_controls();
                        let _ = self.play_track_info(&ep_track, ep_pos, false, false, false);
                        self.save_current_progress();
                        return true;
                    }
                }
                self.vinheta_handover_started = true;
                self.music_dj_duck = 0.42;
                self.sync_spatial_controls();
                self.step_track(true, false);
                return true;
            }
        }

        let Some((st_mode, st_vinheta_every, has_station_vinhetas)) = self
            .stations
            .get(sidx)
            .map(|s| (s.mode, s.vinheta_every, !s.vinhetas.is_empty()))
        else {
            return false;
        };
        let has_active_sink = self.sink.as_ref().map(|s| !s.empty()).unwrap_or(false);
        if self.vinheta_sink.is_none()
            && !self.waiting_next_track_for_vinheta
            && st_mode == StationMode::Radio
            && has_active_sink
        {
            let elapsed = self.current_elapsed();
            let rem = (self.current_duration - elapsed).max(0.0);
            let now = self.now_secs();

            // Boletim do tempo: na primeira brecha, enquanto ainda for verdade.
            if let Some((topic, until)) = self.pending_talk.clone() {
                if now > until {
                    self.pending_talk = None;
                } else if self.current_duration >= 30.0
                    && elapsed >= 6.0
                    && rem >= 14.0
                    && now - self.last_any_vinheta_secs >= 20.0
                    && self.start_forecast(sidx, &topic)
                {
                    self.pending_talk = None;
                    return true;
                }
            }

            // Escapou da policia: comenta agora, por cima da musica; passou da hora, esquece.
            if self.queued_smart_scene == Some(PendingSmartScene::ChaseEscaped) {
                if self.game_ctx.wanted > 0 || now - self.chase_escaped_at_secs > CHASE_ESCAPED_EXPIRES_SECS {
                    self.queued_smart_scene = None;
                } else if self.smart_radio_enabled
                    && self.current_duration >= 30.0
                    && rem >= 12.0
                    && now - self.last_any_vinheta_secs >= 20.0
                    && self.start_smart_vinheta(VinhetaContext::ChaseEscaped, 0.26, None)
                {
                    self.queued_smart_scene = None;
                    return true;
                }
            }

            // 0. Smooth Queued Smart Director Scene at natural outro (Rare Car / Chase Escaped)
            if self.smart_radio_enabled && self.current_duration >= 10.0 {
                if let Some(scene) = self.queued_smart_scene {
                    let (outro_lead, _) = compute_vinheta_timings(self.current_duration, 4.0);
                    if outro_lead > 0.0 && rem <= outro_lead && rem > 0.35 {
                        self.queued_smart_scene = None;
                        match scene {
                            // Ja trocou de carro ou saiu dele: "que nave!" nao vale mais.
                            PendingSmartScene::RareCarRace
                                if !self.game_ctx.in_vehicle
                                    || !(self.game_ctx.vehicle_is_rare
                                        || self.smart_cfg.is_rare_model(&self.game_ctx.vehicle_model)) => {}
                            PendingSmartScene::RareCarRace => {
                                let race_track = self.resolve_smart_track(true);
                                if race_track.is_some()
                                    && self.start_smart_vinheta(VinhetaContext::RareCar, 0.24, race_track)
                                {
                                    self.last_smart_scene_secs = now;
                                    return true;
                                }
                            }
                            PendingSmartScene::ChaseEscaped => {
                                if self.start_smart_vinheta(VinhetaContext::ChaseEscaped, 0.26, None) {
                                    return true;
                                }
                            }
                        }
                    }
                }
            }

            // 0b. Immediate Smart Director Triggers (Smooth rule: only when newly entered rare car or active 2+ star chase)
            if self.smart_radio_enabled
                && !self.vinheta_triggered_for_track
                && self.current_duration >= 20.0
                && rem >= 6.0
            {
                let is_rare = self.game_ctx.vehicle_is_rare
                    || self.smart_cfg.is_rare_model(&self.game_ctx.vehicle_model);
                match decide_rare_car_action(
                    self.smart_radio_enabled,
                    self.game_ctx.in_vehicle,
                    is_rare,
                    self.game_ctx.vehicle_id,
                    &self.seen_rare_vehicle_ids,
                    now,
                    self.last_smart_scene_secs,
                    self.smart_cfg.scene_cooldown_secs,
                    elapsed,
                    self.station_tuned_at_secs,
                ) {
                    RareCarAction::TriggerNow => {
                        if self.game_ctx.vehicle_id != 0 {
                            self.seen_rare_vehicle_ids.push(self.game_ctx.vehicle_id);
                            if self.seen_rare_vehicle_ids.len() > 32 {
                                self.seen_rare_vehicle_ids.remove(0);
                            }
                        }
                        if let Some(race_track) = self.resolve_smart_track(true) {
                            if self.start_smart_vinheta(VinhetaContext::RareCar, 0.24, Some(race_track)) {
                                self.last_smart_scene_secs = now;
                                return true;
                            }
                        }
                    }
                    RareCarAction::QueueOutro => {
                        if self.game_ctx.vehicle_id != 0 {
                            self.seen_rare_vehicle_ids.push(self.game_ctx.vehicle_id);
                            if self.seen_rare_vehicle_ids.len() > 32 {
                                self.seen_rare_vehicle_ids.remove(0);
                            }
                        }
                        self.queued_smart_scene = Some(PendingSmartScene::RareCarRace);
                    }
                    RareCarAction::Ignore => {}
                }

                if self.game_ctx.in_vehicle
                    && !self.in_active_chase_scene
                    && self
                        .wanted_high_since_secs
                        .map(|t| now - t >= 6.0)
                        .unwrap_or(false)
                    && now - self.last_smart_scene_secs >= self.smart_cfg.scene_cooldown_secs
                    && now - self.station_tuned_at_secs >= SCENE_RESPECT_TUNE_SECS
                {
                    if let Some(chase_track) = self.resolve_smart_track(false) {
                        if self.start_smart_vinheta(VinhetaContext::Wanted, 0.24, Some(chase_track)) {
                            self.in_active_chase_scene = true;
                            self.last_smart_scene_secs = now;
                            return true;
                        }
                    }
                }
            }

            // 1. Standard Broadcast DJ Outro-to-Intro Crossfade
            if has_station_vinhetas
                && !self.vinheta_triggered_for_track
                && self.songs_since_vinheta + 1 >= st_vinheta_every
                && self.current_duration >= 10.0
            {
                let (outro_lead, _) = compute_vinheta_timings(self.current_duration, 4.0);
                if outro_lead > 0.0 && rem <= outro_lead && rem > 0.35 {
                    return self.start_radio_vinheta_contextual(sidx, false, 0.28);
                }
            }

            let slow_mo_cinematic = self.game_ctx.stunt_jump || self.game_ctx.slow_mo;

            // 2. Smart Reactions Without Cutting Music (AirJump only — speakers & headphones
            // keep the active station's own DJ voice between tracks instead of injecting `_smart` voices mid-song).
            if self.smart_radio_enabled
                && !slow_mo_cinematic
                && !self.vinheta_triggered_for_track
                && now - self.last_smart_reaction_secs >= self.smart_cfg.reaction_cooldown_secs.max(300.0)
                && now - self.last_any_vinheta_secs >= 120.0
                && rem >= 12.0
                && self.current_duration >= 30.0
            {
                if self.air_jump.is_ready(
                    self.game_ctx.in_vehicle,
                    self.game_ctx.airborne,
                    self.game_ctx.stunt_jump,
                    self.game_ctx.slow_mo,
                    now - self.last_crash_at_secs >= 2.5
                        && !dialogue_blocks_dj(self.game_ctx.dialogue, self.last_dialogue_at_secs, now),
                    now,
                ) {
                    self.air_jump.consume_ready();
                    if self.start_smart_vinheta(VinhetaContext::AirJump, 0.28, None) {
                        self.last_smart_reaction_secs = now;
                        return true;
                    }
                }
            }

            // 3. Cinematic Live Mid-Drive Contextual DJ Moment
            let live_ready = !slow_mo_cinematic
                && now - self.last_any_vinheta_secs >= 240.0
                && now - self.station_tuned_at_secs >= 25.0
                && elapsed >= 22.0
                && rem >= 22.0
                && self.current_duration >= 48.0;
            if has_station_vinhetas && live_ready && !self.vinheta_triggered_for_track {
                let wanted_hit = self.game_ctx.wanted > 0;
                let speed_hit = self
                    .high_speed_since_secs
                    .map(|t| now - t >= 2.5)
                    .unwrap_or(false);
                let rain_hit = self.rain_since_secs.map(|t| now - t >= 2.0).unwrap_or(false);
                let drive_hit = self.game_ctx.in_vehicle
                    && self.game_ctx.speed_kmh >= 30.0
                    && self
                        .driving_since_secs
                        .map(|t| now - t >= 4.0)
                        .unwrap_or(false);
                if wanted_hit || speed_hit || rain_hit || drive_hit {
                    if self.start_radio_vinheta_contextual(sidx, true, 0.25) {
                        // Fala no meio da musica: entra como locutor, sem derrubar a musica de uma vez.
                        self.soften_voice_entry();
                        if self.forced_next_track.is_some() {
                            // DJ announced a specific song ("vou tocar uma música pra tu curtir, receba!"):
                            // duck current track beneath the DJ's voice and crossfade into the announced track!
                            self.waiting_next_track_for_vinheta = true;
                        }
                        return true;
                    }
                }
            }
        }

        false
    }

    fn current_elapsed(&self) -> f64 {
        if self.active_station_idx.is_none() {
            return 0.0;
        }
        self.spatial.load_pos()
    }

    fn update_persisted_state_in_mem(&mut self) {
        if let Some(sidx) = self.active_station_idx {
            if let Some(st) = self.stations.get(sidx) {
                if !self.is_vinheta && !st.tracks.is_empty() {
                    let pos = self.current_elapsed();
                    self.persisted.progress.insert(
                        st.id.clone(),
                        SavedStationProgress {
                            track_index: self.track_index.min(st.tracks.len() - 1),
                            position_secs: pos,
                        },
                    );
                }
                self.persisted.last_station = Some(st.id.clone());
            }
        }
        self.persisted.volume = Some(self.volume);
        self.persisted.wheel_volume = Some(self.wheel_volume);
        self.persisted.listen_secs = self.listen_now();
    }

    fn mark_state_dirty(&mut self) {
        self.update_persisted_state_in_mem();
        self.state_save_dirty = true;
    }

    fn flush_persisted_state(&mut self, force: bool) {
        if force || self.save_now || (self.state_save_dirty && self.last_state_save_at.elapsed() >= Duration::from_secs(2)) {
            self.save_now = false;
            self.update_persisted_state_in_mem();
            save_persisted_state(&self.stations_dir, &self.persisted);
            self.state_save_dirty = false;
            self.last_state_save_at = Instant::now();
        }
    }

    /// Anota onde a musica parou. O arquivo e gravado no fim da volta do motor, DEPOIS de o som
    /// comecar: gravar aqui segurava cada troca de estacao ate o disco (e o antivirus) responder.
    fn save_current_progress(&mut self) {
        self.mark_state_dirty();
        self.save_now = true;
    }

    /// `(acabou de passar um auge, esta no auge, pode trocar agora)` da musica no ar. Aqui so sabemos
    /// quando ela respira: fora disso conta como auge e segue tocando.
    fn read_club_exit(&mut self) -> (bool, bool, bool) {
        (false, !self.spatial.is_energy_dip_ready(), true)
    }

    fn start_club_crossfade(&mut self) {
        let played_now = self.spatial.load_local_pos().max(0.05);
        self.spatial
            .trigger_forced_fade_out(played_now, CLUB_CROSSFADE_SECS as f32);
        let (pan, muffle, gain, mode, reverb) = self.spatial.load_full();
        let fresh_spatial = Arc::new(SpatialControl::new());
        fresh_spatial.set_full(pan, muffle, gain, mode, reverb);
        fresh_spatial.set_native_filters(self.last_native_lpf, self.last_native_hpf);
        fresh_spatial.set_native_q(self.last_native_q);
        fresh_spatial.set_fm_static(self.last_fm_static);
        fresh_spatial.set_native_eq(self.last_eq);
        self.outgoing_spatial = std::mem::replace(&mut self.spatial, fresh_spatial);
        self.outgoing_sink = self.sink.take();
        self.pending_club_mix_in = true;
        self.step_track(true, false);
    }

    fn stop_playback(&mut self, clear_station: bool) {
        self.save_current_progress();
        self.forced_next_track = None;
        self.podcast_pending_episode = None;
        self.pending_club_mix_in = false;
        self.clear_vinheta();
        self.outgoing_sink = None;
        self.sink = None;
        self.active_live_meta = None;
        self.active_live_meta_seq = 0;
        if clear_station {
            self.neighbor_sink = None;
            self.neighbor_key = None;
            self.neighbor_stop_at = None;
            self.pending_next_station = None;
            self.active_station_idx = None;
            self.current_title.clear();
            self.current_artist.clear();
            self.current_duration = 0.0;
            self.vinheta_triggered_for_track = false;
            self.user_paused = false;
            native_meta::set_metadata_state(false, 0);
        }
    }

    fn render_custom_toast(&self, title: &str, subtitle: &str, accent: Option<&str>) {
        self.render_custom_toast_p(title, subtitle, accent, None);
    }

    fn render_custom_toast_p(&self, title: &str, subtitle: &str, accent: Option<&str>, progress: Option<f32>) {
        let cover = self
            .active_station_idx
            .and_then(|i| self.station_covers.get(i))
            .and_then(|c| c.as_ref());
        let rgba = render_toast(&ToastRenderArgs {
            cover,
            title,
            subtitle,
            accent_hex: accent.unwrap_or("#38bdf8"),
            progress,
        });
        let _ = write_toast_surface(&rgba);
    }

    /// Toca a faixa. Se o arquivo nao abrir (MP3 corrompido, formato estranho), NAO fica mudo com o
    /// titulo da estacao anterior na tela: pula para a proxima faixa tocavel da mesma estacao e, se
    /// nenhuma tocar, mostra um aviso verdadeiro em vez de metadados velhos.
    fn play_track_info(
        &mut self,
        track: &TrackInfo,
        seek_secs: f64,
        is_vinheta: bool,
        with_click: bool,
        smooth_fade: bool,
    ) -> bool {
        if self.play_track_info_once(track, seek_secs, is_vinheta, with_click, smooth_fade) {
            return true;
        }
        if is_vinheta || self.stream_handle.is_none() {
            return false; // vinheta e opcional; sem placa de som pular faixa nao adianta
        }
        let Some(sidx) = self.active_station_idx else {
            return false;
        };
        let n = self.stations.get(sidx).map(|s| s.tracks.len()).unwrap_or(0);
        let bad_name = track
            .path
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_else(|| track.title.clone());
        if n > 1 {
            let start = self.stations[sidx]
                .tracks
                .iter()
                .position(|t| t.path == track.path)
                .unwrap_or(self.track_index % n);
            for step in 1..n.min(MAX_UNPLAYABLE_SKIPS + 1) {
                let idx = (start + step) % n;
                let cand = self.stations[sidx].tracks[idx].clone();
                if self.play_track_info_once(&cand, 0.0, false, false, smooth_fade) {
                    self.track_index = idx;
                    self.last_error = Some(format!("Faixa ilegível pulada: {bad_name}"));
                    return true;
                }
            }
        }
        // Nada tocou: o HUD nao pode seguir mostrando a musica da estacao anterior.
        self.sink = None;
        self.current_title = "Faixa indisponível".to_string();
        self.current_artist = self
            .stations
            .get(sidx)
            .map(|s| s.name.clone())
            .unwrap_or_default();
        self.current_duration = 0.0;
        self.last_error = Some(format!("Não consegui tocar: {bad_name}"));
        native_meta::set_metadata_state(false, 0);
        self.mark_state_dirty();
        false
    }

    fn play_track_info_once(
        &mut self,
        track: &TrackInfo,
        seek_secs: f64,
        is_vinheta: bool,
        with_click: bool,
        smooth_fade: bool,
    ) -> bool {
        // So vale para esta tentativa: se o arquivo falhar, a proxima vem da estacao no ar.
        let origin = self.club_pick_origin.take();
        // Non-blocking drop of any previous sink avoids rodio 0.20 Sink::stop+append sleep_until_end deadlock.
        self.sink = None;
        if !self.ensure_audio_device() {
            return false;
        }
        let mut decoder = match Self::open_decoder_safe(&track.path) {
            Ok(d) => d,
            Err(e) => {
                self.last_error = Some(e);
                return false;
            }
        };

        let known_dur = if track.duration_secs > 0.5 {
            track.duration_secs
        } else {
            decoder
                .total_duration()
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0)
        };

        let target_seek = if seek_secs > 1.0 && !is_vinheta && known_dur > 15.0 {
            seek_secs.min((known_dur - 6.0).max(0.0))
        } else {
            0.0
        };

        let mut actual_offset = 0.0;
        if target_seek > 1.0 {
            if decoder.jump(target_seek) {
                actual_offset = target_seek;
            } else if let Ok(fresh) = Self::open_decoder_safe(&track.path) {
                // Fallback to clean start at 0:00 if rodio/symphonia rejected or panicked during seek
                decoder = fresh;
            }
        } else if !is_vinheta && smooth_fade && known_dur >= 25.0 {
            let cue_skip = if self.is_in_club_playback() && known_dur >= 240.0 {
                let club_cue = detect_club_cue_in_secs(&track.path, known_dur);
                if club_cue > 0.0 {
                    club_cue
                } else {
                    detect_leading_silence_secs(&track.path)
                }
            } else {
                detect_leading_silence_secs(&track.path)
            };
            if cue_skip >= 1.2 && cue_skip < known_dur - 15.0 {
                if decoder.jump(cue_skip) {
                    actual_offset = cue_skip;
                } else if let Ok(fresh) = Self::open_decoder_safe(&track.path) {
                    decoder = fresh;
                }
            }
        }

        let new_sink = match self.stream_handle.as_ref().and_then(|h| Sink::try_new(h).ok()) {
            Some(s) => s,
            None => {
                self.reset_audio_device();
                if !self.ensure_audio_device() {
                    return false;
                }
                match self.stream_handle.as_ref().map(Sink::try_new) {
                    Some(Ok(s)) => s,
                    Some(Err(e)) => {
                        self.last_error = Some(format!("Erro ao abrir sink de áudio: {e}"));
                        return false;
                    }
                    None => return false,
                }
            }
        };

        if with_click {
            new_sink.append(TuningClickSource::new(Arc::clone(&self.spatial)));
        }
        let voice_gain = if is_vinheta {
            self.voice_gain_for(&track.path)
        } else {
            None
        };
        let use_club_mix_in = !is_vinheta && self.pending_club_mix_in;
        self.pending_club_mix_in = false;
        self.spatial.set_dj_mix_in(if use_club_mix_in {
            CLUB_CROSSFADE_SECS as f32
        } else {
            0.0
        });
        let mut spatial_decoder = SpatialSource::new(
            decoder.convert_samples::<f32>(),
            Arc::clone(&self.spatial),
            actual_offset,
            known_dur,
            smooth_fade && !is_vinheta,
        )
        .with_static_gain(voice_gain);
        // Apertou "proxima": a musica entra na hora, sem subir devagar.
        if std::mem::take(&mut self.quick_start) && !is_vinheta {
            spatial_decoder.fade_in_secs = QUICK_FADE_IN_SECS;
        }
        if !is_vinheta {
            spatial_decoder = spatial_decoder.with_sidechain(Arc::clone(&self.vinheta_spatial));
        }
        new_sink.append(spatial_decoder);
        new_sink.set_volume(self.effective_volume());
        if self.is_effectively_paused() {
            new_sink.pause();
        } else {
            new_sink.play();
        }
        self.sink = Some(new_sink);
        self.last_heartbeat = self
            .spatial
            .load_heartbeat()
            .wrapping_add(self.vinheta_spatial.load_heartbeat());
        self.last_heartbeat_at = Instant::now();

        self.is_vinheta = is_vinheta;
        if !is_vinheta {
            self.vinheta_triggered_for_track = false;
            self.waiting_next_track_for_vinheta = false;
        }
        self.current_title = if is_vinheta {
            format!("[Locução] {}", track.title)
        } else {
            track.title.clone()
        };
        self.current_artist = if is_vinheta {
            String::new()
        } else {
            track.artist.clone()
        };
        self.current_duration = known_dur;
        self.last_error = None;
        if !is_vinheta {
            let active_id = self
                .active_station_idx
                .and_then(|i| self.stations.get(i))
                .map(|s| s.id.clone())
                .unwrap_or_default();
            self.playing_track = Some((origin.unwrap_or(active_id), track.clone()));
            if self.is_in_club_playback() {
                self.sync_club_visuals();
            }
        }
        native_meta::set_metadata_state(true, 0);
        true
    }

    fn select_station(&mut self, station_id: &str, toggle: bool, after_current: bool) {
        if after_current && !toggle {
            let new_idx = self.stations.iter().position(|s| s.id == station_id);
            if let (Some(ni), Some(cur_idx)) = (new_idx, self.active_station_idx) {
                if ni != cur_idx && !self.user_paused && !self.auto_paused {
                    let has_active_sink = self.sink.as_ref().map(|s| !s.empty()).unwrap_or(false);
                    let remaining = (self.current_duration - self.current_elapsed()).max(0.0);
                    if has_active_sink && remaining > 2.5 {
                        self.pending_next_station = Some(station_id.to_string());
                        return;
                    }
                }
            }
        }
        self.pending_next_station = None;
        // Entrou no carro que vinha tocando: e a mesma radio, entao sem o clique de trocar de estacao.
        let same = self.neighbor_heard.is_some_and(|(i, at)| {
            self.now_secs() - at < 600.0 && self.neighbor_sink.is_some() && self.stations.get(i).is_some_and(|s| s.id == station_id)
        });
        self.select_station_inner(station_id, toggle, !same);
    }

    fn play_live_station(&mut self, sidx: usize, with_click: bool) -> bool {
        let (url, fallbacks, uuid, st_name) = {
            let Some(st) = self.stations.get(sidx) else {
                return false;
            };
            let Some(u) = st.stream_url.clone() else {
                self.last_error = Some(format!("Stream ao vivo sem URL: {}", st.name));
                return false;
            };
            (u, st.fallback_urls.clone(), st.radio_browser_uuid.clone(), st.name.clone())
        };

        self.active_live_meta = None;
        self.active_live_meta_seq = 0;
        self.playing_track = None;
        self.sink = None;
        if !self.ensure_audio_device() {
            return false;
        }
        let new_sink = match self.stream_handle.as_ref().and_then(|h| Sink::try_new(h).ok()) {
            Some(s) => s,
            None => {
                self.reset_audio_device();
                if !self.ensure_audio_device() {
                    return false;
                }
                match self.stream_handle.as_ref().map(Sink::try_new) {
                    Some(Ok(s)) => s,
                    Some(Err(e)) => {
                        self.last_error = Some(format!("Erro ao abrir sink ao vivo: {e}"));
                        return false;
                    }
                    None => return false,
                }
            }
        };

        if with_click {
            new_sink.append(TuningClickSource::new(Arc::clone(&self.spatial)));
        }
        let (live_src, meta) = LiveStreamSource::spawn(url, fallbacks, uuid, st_name.clone());
        let spatial_live = SpatialSource::new(live_src, Arc::clone(&self.spatial), 0.0, 0.0, true);
        new_sink.append(spatial_live);
        new_sink.set_volume(self.effective_volume());
        if self.is_effectively_paused() {
            new_sink.pause();
        } else {
            new_sink.play();
        }

        self.sink = Some(new_sink);
        self.active_live_meta = Some(meta);
        self.active_live_meta_seq = 0;
        self.is_vinheta = false;
        self.waiting_next_track_for_vinheta = false;
        self.current_title = "Conectando ao vivo...".to_string();
        self.current_artist = st_name;
        self.current_duration = 0.0;
        self.last_error = None;
        native_meta::set_metadata_state(true, 0);
        true
    }

    fn poll_live_meta(&mut self) -> bool {
        let Some(meta_arc) = self.active_live_meta.clone() else {
            return false;
        };
        let Ok(m) = meta_arc.try_lock() else {
            return false;
        };
        if m.seq == self.active_live_meta_seq {
            return false;
        }
        self.active_live_meta_seq = m.seq;
        let (st_name, st_sub) = self
            .active_station_idx
            .and_then(|i| self.stations.get(i))
            .map(|s| (s.name.clone(), s.subtitle.clone()))
            .unwrap_or_default();
        if !m.title.is_empty() {
            self.current_title = m.title.clone();
            self.current_artist = if !m.artist.is_empty() {
                m.artist.clone()
            } else {
                st_name
            };
        } else if m.connected {
            self.current_title = if st_sub.is_empty() {
                "Ao Vivo".to_string()
            } else {
                format!("Ao Vivo • {st_sub}")
            };
            self.current_artist = st_name;
        } else {
            self.current_title = if m.status.is_empty() {
                "Conectando ao vivo...".to_string()
            } else {
                m.status.clone()
            };
            self.current_artist = st_name;
        }
        true
    }

    fn select_station_inner(&mut self, station_id: &str, toggle: bool, with_click: bool) {
        let Some(new_idx) = self.stations.iter().position(|s| s.id == station_id) else {
            self.last_error = Some(format!("Estação não encontrada: {station_id}"));
            return;
        };

        if self.active_station_idx == Some(new_idx) {
            if toggle {
                self.toggle_pause();
                return;
            }
            if self.user_paused {
                self.toggle_pause();
            }
            return;
        }

        self.forced_next_track = None;
        self.podcast_pending_episode = None;
        self.clear_vinheta();
        self.outgoing_sink = None;
        self.sink = None;
        self.active_live_meta = None;
        self.active_live_meta_seq = 0;
        self.save_current_progress();
        self.station_tuned_at_secs = self.now_secs();
        if let Some(old) = self.active_station_idx.and_then(|i| self.stations.get(i)) {
            self.station_left_at.insert(old.id.clone(), Instant::now());
        }

        if self.stations[new_idx].is_live {
            self.active_station_idx = Some(new_idx);
            self.user_paused = false;
            let _ = self.play_live_station(new_idx, with_click);
            self.mark_state_dirty();
            return;
        }

        if self.stations[new_idx].tracks.is_empty() {
            self.active_station_idx = Some(new_idx);
            self.current_title = "Pasta vazia (adicione MP3/WAV/OGG/FLAC)".to_string();
            // Sem limpar o artista/metadados o HUD seguia mostrando a faixa da estacao anterior.
            self.current_artist = self.stations[new_idx].name.clone();
            self.current_duration = 0.0;
            self.user_paused = false;
            self.sink = None;
            native_meta::set_metadata_state(false, 0);
            self.mark_state_dirty();
            return;
        }

        // If user was paused on this radio station and re-selected it, resume its clock cleanly
        if let Some(Some(clock)) = self.radio_clocks.get_mut(new_idx) {
            if let Some(p_el) = clock.paused_elapsed.take() {
                clock.track_started_at = Instant::now()
                    .checked_sub(Duration::from_secs_f64(p_el))
                    .unwrap_or_else(Instant::now);
            }
        }

        self.active_station_idx = Some(new_idx);
        self.user_paused = false;
        self.seat_hook_clock_on_first_tune(new_idx);

        let mode = self.stations[new_idx].mode;
        let (track_idx, seek_secs, track) = if mode == StationMode::Radio {
            // Tune into the station's continuous live FM broadcast clock!
            let (idx, pos) = self.advance_radio_clock(new_idx).unwrap_or((0, 0.0));
            let tr = self.stations[new_idx].tracks[idx].clone();
            (idx, pos, tr)
        } else {
            let st = &self.stations[new_idx];
            let saved = self.persisted.progress.get(&st.id).cloned();
            let (idx, pos) = match saved {
                Some(p) => (p.track_index % st.tracks.len(), p.position_secs),
                None => (0, 0.0),
            };
            (idx, pos, st.tracks[idx].clone())
        };

        self.track_index = track_idx;
        let is_radio = mode == StationMode::Radio;
        if is_radio {
            self.record_recent_track(new_idx, &track);
        } else if seek_secs <= 3.0
            && !self.stations[new_idx].vinhetas.is_empty()
            // conversa do jogo rolando: pula a abertura e vai direto ao episodio
            && !self.dj_must_stay_quiet()
        {
            let mut tmp_rng = self.rng_state;
            let picked = select_podcast_vinheta_idx(
                &self.stations[new_idx].vinhetas,
                VinhetaContext::PodcastIntro,
                &self.recent_vinhetas,
                &mut tmp_rng,
            );
            self.rng_state = tmp_rng;
            if let Some(v_idx) = picked {
                let clip_title = self.stations[new_idx].vinhetas[v_idx].track.title.clone();
                let st_name = self.stations[new_idx].name.clone();
                if self.start_vinheta_clip(new_idx, v_idx, 0.72) {
                    self.is_vinheta = true;
                    self.vinheta_is_podcast_intro = true;
                    self.waiting_next_track_for_vinheta = true;
                    self.podcast_pending_episode = Some((track_idx, 0.0));
                    self.current_title = format!("[Abertura] {clip_title}");
                    self.current_artist = st_name;
                    self.current_duration = self.vinheta_duration;
                    self.last_error = None;
                    native_meta::set_metadata_state(true, 0);
                    self.mark_state_dirty();
                    return;
                }
            }
        }
        let _ = self.play_track_info(&track, seek_secs, false, with_click, is_radio);
        self.mark_state_dirty();
    }

    fn toggle_pause(&mut self) {
        let Some(sidx) = self.active_station_idx else {
            return;
        };
        let cur_el = self.current_elapsed();
        self.user_paused = !self.user_paused;
        if let Some(Some(clock)) = self.radio_clocks.get_mut(sidx) {
            if self.user_paused {
                clock.paused_elapsed = Some(cur_el);
            } else if let Some(p_el) = clock.paused_elapsed.take() {
                clock.track_started_at = Instant::now()
                    .checked_sub(Duration::from_secs_f64(p_el))
                    .unwrap_or_else(Instant::now);
            }
        }
        self.sync_all_sink_pause_states();
        self.save_current_progress();
    }

    fn step_track(&mut self, forward: bool, allow_vinheta: bool) {
        self.step_track_by(if forward { 1 } else { -1 }, allow_vinheta);
    }

    /// Clima: se a hora/tempo pedem uma musica mais calma ou mais agitada, troca a proxima da
    /// fila por uma das seguintes que combine melhor (sempre da mesma estacao).
    fn apply_mood_to_queue(&mut self, sidx: usize, clock: &mut RadioClock) {
        if self.seat_memory(sidx, clock) {
            return;
        }
        let raining = self.rain_since_secs.is_some();
        // Calma fora de lugar (dubstep triste, por exemplo) espera a madrugada ou a chuva.
        if self.game_ctx.hour >= 0 && !crate::rotation::calm_hour(self.game_ctx.hour, raining) {
            if let Some(st) = self.stations.get(sidx) {
                let calm = |i: usize| st.tracks.get(i).is_some_and(|t| crate::rotation::tag_of(t).calm);
                let heard = |i: usize| st.tracks.get(i).is_some_and(|t| self.heard.has(&t.path));
                let len = clock.order.len();
                let cur = clock.cursor % len.max(1);
                if len > 0 && calm(clock.order[cur]) {
                    let was = crate::rotation::tag_of(&st.tracks[clock.order[cur]]).known;
                    // So da lugar a outra da mesma volta: se das nunca ouvidas so sobrou ela, toca ja.
                    let fresh = !heard(clock.order[cur]);
                    let ok = |k: &usize| !calm(clock.order[*k]) && !(fresh && heard(clock.order[*k]));
                    let same = |k: &usize| crate::rotation::tag_of(&st.tracks[clock.order[*k]]).known == was;
                    let next = (cur + 1..len).filter(ok).find(same).or_else(|| (cur + 1..len).find(ok));
                    if let Some(k) = next {
                        clock.order.swap(cur, k);
                    }
                }
            }
        }
        let Some(target) =
            crate::mood::mood_target(self.game_ctx.hour, raining, self.game_ctx.speed_kmh)
        else {
            return;
        };
        let len = clock.order.len();
        if len < 3 {
            return;
        }
        let Some(st) = self.stations.get(sidx) else {
            return;
        };
        let Ok(energy) = self.track_energy.lock() else {
            return;
        };
        let station: Vec<f32> = st.tracks.iter().filter_map(|t| energy.get(&t.path).copied()).collect();
        if station.len() < 6 {
            return; // ainda medindo esta estacao
        }
        let look = crate::mood::MOOD_LOOKAHEAD.min(len - 1);
        // Sem dar a volta na fila (traria de novo uma que ja tocou) nem passar na frente das nunca ouvidas.
        let cur = clock.cursor % len;
        let heard = |pos: usize| st.tracks.get(clock.order[pos]).is_some_and(|t| self.heard.has(&t.path));
        let fresh = !heard(cur);
        let positions: Vec<usize> =
            (cur..len.min(cur + look)).take_while(|&p| !(fresh && heard(p))).collect();
        let candidates: Vec<Option<f32>> = positions
            .iter()
            .map(|&pos| {
                st.tracks
                    .get(clock.order[pos])
                    .and_then(|t| energy.get(&t.path))
                    .map(|&e| crate::mood::percentile(e, &station))
            })
            .collect();
        let pick = crate::mood::pick_candidate(target, &candidates);
        if pick > 0 {
            clock.order.swap(positions[0], positions[pick]);
        }
    }

    fn can_mix_into(&self, sidx: usize) -> bool {
        self.stations
            .get(sidx)
            .is_some_and(|s| !s.is_live && s.mode == StationMode::Radio && !s.tracks.is_empty())
    }

    fn step_track_by(&mut self, delta: isize, allow_vinheta: bool) {
        if delta == 0 {
            return;
        }
        let forward = delta > 0;
        if forward {
            if let Some(forced) = self.forced_next_track.take() {
                match forced {
                    ForcedNextTrack::Station(target_sidx, target_tidx) => {
                        if let (Some(cur_sidx), Some(target_st)) =
                            (self.active_station_idx, self.stations.get(target_sidx))
                        {
                            if let Some(track) = target_st.tracks.get(target_tidx).cloned() {
                                if target_sidx != cur_sidx {
                                    self.pending_next_station = Some(self.stations[cur_sidx].id.clone());
                                }
                                self.active_station_idx = Some(target_sidx);
                                self.track_index = target_tidx;
                                self.user_paused = false;
                                if let Some(Some(clock)) = self.radio_clocks.get_mut(target_sidx) {
                                    clock.jump_to(target_tidx);
                                    clock.paused_elapsed = None;
                                    clock.track_started_at = Instant::now();
                                }
                                let is_radio = target_st.mode == StationMode::Radio;
                                if is_radio {
                                    self.record_recent_track(target_sidx, &track);
                                }
                                let _ = self.play_track_info(&track, 0.0, false, false, is_radio);
                                self.mark_state_dirty();
                                return;
                            }
                        }
                    }
                    ForcedNextTrack::External(track) => {
                        self.user_paused = false;
                        // Entra com fade e sem o silencio do inicio: chega no embalo da fala do DJ.
                        let _ = self.play_track_info(&track, 0.0, false, false, true);
                        return;
                    }
                }
            }
            if let Some(next_st) = self.pending_next_station.take() {
                // Troca de repertorio da casa no meio da mixagem: `select_station_inner` derrubaria a
                // musica que esta saindo e entraria na nova ja pela metade (o corte seco na pista).
                let mixable = self
                    .stations
                    .iter()
                    .position(|s| s.id == next_st)
                    .filter(|&i| self.pending_club_mix_in && self.can_mix_into(i));
                let Some(new_idx) = mixable else {
                    self.select_station_inner(&next_st, false, false);
                    return;
                };
                self.save_current_progress();
                self.active_station_idx = Some(new_idx);
                self.user_paused = false;
                self.station_tuned_at_secs = self.now_secs();
                self.seat_hook_clock_on_first_tune(new_idx);
            }
        }
        let Some(sidx) = self.active_station_idx else {
            return;
        };
        if self.stations[sidx].is_live {
            return;
        }
        let (track_count, shuffle, mode, vinheta_count, vinheta_every) = {
            let st = &self.stations[sidx];
            (
                st.tracks.len(),
                st.shuffle,
                st.mode,
                st.vinhetas.len(),
                st.vinheta_every,
            )
        };
        if track_count == 0 {
            return;
        }

        if delta > 0 && self.is_dance_nightclub_mode() {
            if let Some((pick_sidx, pick_tidx)) = self.pick_next_club_2x2_track() {
                if let Some(track) = self
                    .stations
                    .get(pick_sidx)
                    .and_then(|s| s.tracks.get(pick_tidx))
                    .cloned()
                {
                    // Keep `active_station_idx` unchanged so `luau/vicewaves.luau` never fights club station sync!
                    let origin = self.stations[pick_sidx].id.clone();
                    self.club_pick_origin = (pick_sidx != sidx).then_some(origin);
                    if self.play_track_info(&track, 0.0, false, false, true) {
                        if pick_sidx == sidx {
                            self.track_index = pick_tidx;
                        }
                        self.mark_state_dirty();
                        return;
                    }
                }
            }
        }

        if allow_vinheta
            && !self.is_in_club_playback()
            && delta.abs() == 1
            && !self.vinheta_triggered_for_track
            && mode == StationMode::Radio
            && vinheta_count > 0
            && self.songs_since_vinheta + 1 >= vinheta_every
        {
            if self.start_radio_vinheta_contextual(sidx, false, 0.28) {
                self.sink = None;
                self.is_vinheta = true;
                self.waiting_next_track_for_vinheta = true;
                return;
            }
        }

        if allow_vinheta
            && !self.is_in_club_playback()
            && delta == 1
            && !self.vinheta_triggered_for_track
            && mode == StationMode::Podcast
            && vinheta_count > 0
            // conversa do jogo rolando: sem encerramento falado, segue para o proximo episodio
            && !self.dj_must_stay_quiet()
        {
            let mut tmp_rng = self.rng_state;
            let picked = select_podcast_vinheta_idx(
                &self.stations[sidx].vinhetas,
                VinhetaContext::PodcastOutro,
                &self.recent_vinhetas,
                &mut tmp_rng,
            );
            self.rng_state = tmp_rng;
            if let Some(v_idx) = picked {
                let next_ep = (self.track_index + 1) % track_count;
                if self.start_vinheta_clip(sidx, v_idx, 0.72) {
                    self.sink = None;
                    self.is_vinheta = true;
                    self.vinheta_is_podcast_intro = true;
                    self.waiting_next_track_for_vinheta = true;
                    self.podcast_pending_episode = Some((next_ep, 0.0));
                    return;
                }
            }
        }

        if !self.vinheta_triggered_for_track && !self.is_vinheta {
            self.songs_since_vinheta = self.songs_since_vinheta.saturating_add(delta.unsigned_abs());
        }

        let next_idx = if mode == StationMode::Radio {
            // Step directly along this station's persistent broadcast sequence (`RadioClock`)!
            let mut chosen = None;
            if let Some(Some(mut clock)) = self.radio_clocks.get_mut(sidx).map(|c| c.take()) {
                let len = clock.order.len().max(1);
                let len_i = len as isize;
                let raw_next = (clock.cursor as isize) + delta;
                if delta > 0 && raw_next >= len_i {
                    clock.cursor = raw_next.rem_euclid(len_i) as usize;
                    if shuffle && len > 2 {
                        let (avoid_artists, avoid_tracks) =
                            extract_tail_history(&self.stations[sidx].tracks, &clock.order);
                        clock.order = self.plan_station(sidx, &avoid_artists, &avoid_tracks);
                    }
                } else {
                    clock.cursor = raw_next.rem_euclid(len_i) as usize;
                }
                if delta == 1 {
                    self.apply_mood_to_queue(sidx, &mut clock);
                }
                clock.track_started_at = Instant::now();
                clock.paused_elapsed = None;
                let idx = clock.order[clock.cursor % clock.order.len().max(1)];
                chosen = Some(idx);
                self.radio_clocks[sidx] = Some(clock);
            }
            chosen.unwrap_or_else(|| {
                ((self.track_index as isize) + delta).rem_euclid(track_count as isize) as usize
            })
        } else {
            ((self.track_index as isize) + delta).rem_euclid(track_count as isize) as usize
        };

        self.track_index = next_idx;
        let track = self.stations[sidx].tracks[next_idx].clone();
        self.user_paused = false;
        let is_radio = mode == StationMode::Radio;
        if is_radio {
            self.record_recent_track(sidx, &track);
        }
        let _ = self.play_track_info(&track, 0.0, false, false, is_radio);
        self.mark_state_dirty();
    }

    fn seek_delta(&mut self, delta: f64) {
        let Some(sidx) = self.active_station_idx else {
            return;
        };
        if self.is_vinheta || self.stations[sidx].is_live {
            return;
        }
        let cur = self.current_elapsed();
        let mut target = (cur + delta).max(0.0);
        if self.current_duration > 2.0 {
            target = target.min(self.current_duration - 1.5);
        }
        if let Some(Some(clock)) = self.radio_clocks.get_mut(sidx) {
            if self.user_paused {
                clock.paused_elapsed = Some(target);
            } else {
                clock.track_started_at = Instant::now()
                    .checked_sub(Duration::from_secs_f64(target))
                    .unwrap_or_else(Instant::now);
            }
        }
        self.forced_next_track = None;
        self.podcast_pending_episode = None;
        self.clear_vinheta();
        let mode = self.stations[sidx].mode;
        if let Some(track) = self.stations[sidx].tracks.get(self.track_index).cloned() {
            let _ = self.play_track_info(&track, target, false, false, mode == StationMode::Radio);
        }
        self.mark_state_dirty();
    }

    fn play_specific_track(&mut self, station_id: &str, track_query: &str, start_secs: f64) {
        let found = resolve_track_query_candidates(&self.stations, station_id, track_query);

        let Some((play_idx, track_idx)) = found else {
            self.pending_next_station = None;
            self.select_station_inner(station_id, false, false);
            return;
        };

        if self.stations[play_idx].id != station_id
            && self.stations.iter().any(|s| s.id == station_id)
        {
            self.pending_next_station = Some(station_id.to_string());
        } else {
            self.pending_next_station = None;
        }

        self.forced_next_track = None;
        self.podcast_pending_episode = None;
        self.clear_vinheta();
        self.outgoing_sink = None;
        self.sink = None;
        self.save_current_progress();
        self.station_tuned_at_secs = self.now_secs();
        self.active_station_idx = Some(play_idx);
        self.user_paused = false;
        self.track_index = track_idx;

        if let Some(Some(clock)) = self.radio_clocks.get_mut(play_idx) {
            clock.jump_to(track_idx);
            clock.paused_elapsed = None;
            clock.track_started_at = Instant::now()
                .checked_sub(Duration::from_secs_f64(start_secs.max(0.0)))
                .unwrap_or_else(Instant::now);
        }

        let is_radio = self.stations[play_idx].mode == StationMode::Radio;
        let track = self.stations[play_idx].tracks[track_idx].clone();
        if is_radio {
            self.record_recent_track(play_idx, &track);
        }
        let _ = self.play_track_info(&track, start_secs.max(0.0), false, false, is_radio);
        self.mark_state_dirty();
    }

    #[inline]
    fn is_effectively_paused(&self) -> bool {
        self.user_paused || self.auto_paused || self.vm_suspended_paused
    }

    fn sync_all_sink_pause_states(&self) {
        let paused = self.is_effectively_paused();
        if let Some(sink) = &self.sink {
            if paused {
                sink.pause();
            } else if self.active_station_idx.is_some() {
                sink.play();
            }
        }
        if let Some(os) = &self.outgoing_sink {
            if paused {
                os.pause();
            } else if self.active_station_idx.is_some() {
                os.play();
            }
        }
        if let Some(v_sink) = &self.vinheta_sink {
            if paused {
                v_sink.pause();
            } else if self.active_station_idx.is_some() {
                v_sink.play();
            }
        }
        if let Some(n_sink) = &self.neighbor_sink {
            if paused {
                n_sink.pause();
            } else {
                n_sink.play();
            }
        }
    }

    fn sync_vm_suspend(&mut self, suspended: bool) {
        if self.keep_playing_in_menu {
            let changed = self.menu_duck_active != suspended || self.vm_suspended_paused;
            self.vm_suspended_paused = false;
            self.menu_duck_active = suspended;
            if changed {
                self.sync_spatial_controls();
                self.sync_all_sink_pause_states();
                if !suspended {
                    self.last_heartbeat = self
                        .spatial
                        .load_heartbeat()
                        .wrapping_add(self.vinheta_spatial.load_heartbeat());
                    self.last_heartbeat_at = Instant::now();
                    self.last_listen_tick = Instant::now();
                }
            }
            return;
        }
        if self.menu_duck_active {
            self.menu_duck_active = false;
            self.sync_spatial_controls();
        }
        if self.vm_suspended_paused == suspended {
            return;
        }
        self.vm_suspended_paused = suspended;
        if !self.game_paused {
            if let Some(sidx) = self.active_station_idx {
                let cur_el = self.current_elapsed();
                if let Some(Some(clock)) = self.radio_clocks.get_mut(sidx) {
                    if suspended {
                        clock.paused_elapsed = Some(cur_el);
                    } else if let Some(p_el) = clock.paused_elapsed.take() {
                        clock.track_started_at = Instant::now()
                            .checked_sub(Duration::from_secs_f64(p_el))
                            .unwrap_or_else(Instant::now);
                    }
                }
            }
        }
        self.sync_all_sink_pause_states();
        if !suspended {
            self.last_heartbeat = self
                .spatial
                .load_heartbeat()
                .wrapping_add(self.vinheta_spatial.load_heartbeat());
            self.last_heartbeat_at = Instant::now();
            self.last_listen_tick = Instant::now();
        }
    }

    fn set_duck(
        &mut self,
        factor: f32,
        auto_pause: bool,
        game_paused: bool,
        car_only: Option<bool>,
        pan: f32,
        muffle: f32,
        acoustic_mode: u8,
        reverb: f32,
        native_lpf: u32,
        native_hpf: u32,
        fm_static: f32,
        eq: (u16, f32, f32, u16, f32, f32),
    ) {
        if let Some(co) = car_only {
            self.car_only = co;
        }
        let was_game_paused = self.game_paused;
        self.game_paused = game_paused;
        if was_game_paused != game_paused {
            if let Some(sidx) = self.active_station_idx {
                let cur_el = self.current_elapsed();
                if let Some(Some(clock)) = self.radio_clocks.get_mut(sidx) {
                    if game_paused {
                        clock.paused_elapsed = Some(cur_el);
                    } else if let Some(p_el) = clock.paused_elapsed.take() {
                        clock.track_started_at = Instant::now()
                            .checked_sub(Duration::from_secs_f64(p_el))
                            .unwrap_or_else(Instant::now);
                    }
                }
            }
        }
        self.duck = factor.clamp(0.0, 1.65);
        self.last_pan = pan;
        self.last_muffle = muffle;
        self.last_acoustic_mode = acoustic_mode;
        self.last_reverb = reverb;
        self.last_native_lpf = native_lpf;
        self.last_native_hpf = native_hpf;
        self.last_fm_static = fm_static.clamp(0.0, 1.0);
        self.last_eq = eq;
        self.sync_spatial_controls();
        if self.is_in_club_playback() {
            self.cancel_active_vinheta_for_club();
        }
        let prev_auto = self.auto_paused;
        self.auto_paused = auto_pause;
        if prev_auto != auto_pause {
            let now = self.now_secs();
            if auto_pause {
                self.voice_paused_at_secs = self.vinheta_sink.is_some().then_some(now);
            } else if let Some(at) = self.voice_paused_at_secs.take() {
                // A fala parou no meio quando o jogador saiu do carro. Voltou bem depois: o momento
                // (chuva, noite, policia) ja passou, entao ela termina calada e a musica segue.
                if now - at > PAUSED_VOICE_EXPIRES_SECS
                    && self.vinheta_sink.is_some()
                    && !self.vinheta_is_podcast_intro
                {
                    self.dj_voice_fade_out = Some((now, 0.0));
                    self.sync_spatial_controls();
                }
            }
            // Na pista a ordem e do 2x2, nao do relogio da estacao: depois de uma cena a mesma musica
            // continua, em vez de pular para outra.
            if prev_auto && !auto_pause && !self.user_paused && !was_game_paused && !self.is_dance_nightclub_mode() {
                // Re-entering a vehicle / 3D speaker zone: if this is an FM Radio station and the live
                // broadcast moved ahead by >4s while you were away on foot, sync seamlessly to live air!
                if let Some(sidx) = self.active_station_idx {
                    if self.stations.get(sidx).map(|s| s.mode) == Some(StationMode::Radio) && !self.is_vinheta {
                        if let Some((live_idx, live_pos)) = self.advance_radio_clock(sidx) {
                            let cur_el = self.current_elapsed();
                            if live_idx != self.track_index || (live_pos - cur_el).abs() > 4.0 {
                                self.track_index = live_idx;
                                let track = self.stations[sidx].tracks[live_idx].clone();
                                let _ = self.play_track_info(&track, live_pos, false, false, true);
                                return;
                            }
                        }
                    }
                }
            }
            self.sync_all_sink_pause_states();
            if auto_pause {
                self.save_current_progress();
            }
        }
    }

    fn set_context(&mut self, ctx: GameContext) {
        let now = self.now_secs();
        if ctx.in_vehicle && ctx.speed_kmh >= 135.0 {
            if self.high_speed_since_secs.is_none() {
                self.high_speed_since_secs = Some(now);
            }
        } else {
            self.high_speed_since_secs = None;
        }
        if ctx.rain >= 0.22 {
            if self.rain_since_secs.is_none() {
                self.rain_since_secs = Some(now);
            }
        } else {
            self.rain_since_secs = None;
        }
        if ctx.in_vehicle {
            if self.driving_since_secs.is_none() {
                self.driving_since_secs = Some(now);
            }
        } else {
            self.driving_since_secs = None;
        }
        if ctx.in_vehicle && ctx.wanted >= 2 {
            if self.wanted_high_since_secs.is_none() {
                self.wanted_high_since_secs = Some(now);
            }
            self.wanted_clear_since_secs = None;
        } else {
            self.wanted_high_since_secs = None;
            if self.in_active_chase_scene && ctx.wanted == 0 {
                let clear_since = *self.wanted_clear_since_secs.get_or_insert(now);
                if now - clear_since >= 4.0 {
                    self.in_active_chase_scene = false;
                    self.wanted_clear_since_secs = None;
                    if self.smart_radio_enabled {
                        self.queued_smart_scene = Some(PendingSmartScene::ChaseEscaped);
                        self.chase_escaped_at_secs = now;
                    }
                }
            } else {
                self.wanted_clear_since_secs = None;
            }
        }
        if ctx.dialogue {
            self.last_dialogue_at_secs = now;
            // Conversa comecou com o DJ no ar (ou prestes a entrar): o jogo tem prioridade.
            if !self.game_ctx.dialogue && self.vinheta_sink.is_some() && self.dj_voice_fade_out.is_none() {
                self.dj_voice_fade_out = Some((now, DIALOGUE_DJ_FADE_OUT_SECS));
            }
        }
        if ctx.in_vehicle && ctx.crash_pulse != self.game_ctx.crash_pulse {
            // Batida nao mexe no som (pedido do autor): so evita comentario de salto logo depois.
            self.last_crash_at_secs = now;
        }
        if let Some(landed) = self.air_jump.update(
            ctx.in_vehicle,
            ctx.airborne,
            ctx.stunt_jump,
            ctx.slow_mo,
            now,
        ) {
            let roll = (self.next_rand() % 10_000) as f64 / 10_000.0;
            let delay = JUMP_COMMENT_DELAY_MIN_SECS
                + JUMP_COMMENT_DELAY_SPAN_SECS * ((self.next_rand() % 10_000) as f64 / 10_000.0);
            self.air_jump.schedule(landed, roll, delay);
        }
        if ctx.speaker_active || matches!(self.last_acoustic_mode, 2..=4) {
            if self.speaker_since_secs.is_none() {
                self.speaker_since_secs = Some(now);
            }
        } else {
            self.speaker_since_secs = None;
        }
        if ctx.headphones_active && !ctx.in_vehicle {
            if self.headphones_since_secs.is_none() {
                self.headphones_since_secs = Some(now);
            }
        } else {
            self.headphones_since_secs = None;
        }
        if ctx.hour >= 0 {
            native_meta::set_club_game_hour(ctx.hour);
        }
        if ctx.in_club {
            self.sync_club_visuals();
        }
        self.game_ctx = ctx;
        if self.is_in_club_playback() {
            self.cancel_active_vinheta_for_club();
        }
    }

    fn rescan(&mut self) -> usize {
        self.forced_next_track = None;
        self.podcast_pending_episode = None;
        self.active_vinheta_clip_idx = None;
        let prev_id = self
            .active_station_idx
            .and_then(|i| self.stations.get(i))
            .map(|s| s.id.clone());
        let prev_track = self
            .active_station_idx
            .and_then(|i| self.stations.get(i))
            .and_then(|s| s.tracks.get(self.track_index))
            .map(|t| t.path.clone());
        self.save_current_progress();
        let unpacked = crate::stations::unpack_dropped_packs(&self.stations_dir);
        crate::stations::sync_clubs_json(&self.scripts_dir, &self.stations_dir);
        self.clubs_gen = self.clubs_gen.wrapping_add(1);
        self.smart_cfg = load_smart_radio_config(&self.stations_dir);
        self.smart_pool = scan_smart_radio_pool(&self.stations_dir);
        self.stations = scan_stations(&self.stations_dir);
        self.club_intl_bag.clear();
        self.club_funk_bag.clear();
        self.club_last_picked = None;
        append_world_radios(&self.stations_dir, &mut self.stations);
        self.station_covers = Self::decode_station_covers(&mut self.stations);
        Self::export_wheel_tiles(&self.scripts_dir, &self.stations, &self.station_covers);
        self.rebuild_radio_clocks();
        self.cover_epoch += 1;
        self.active_station_idx = prev_id
            .as_deref()
            .and_then(|id| self.stations.iter().position(|s| s.id == id));
        // Musicas novas/removidas mudam a ordem: o indice antigo apontaria para outra faixa
        // (o "proxima" pulava para o lugar errado). Reencontra a que esta tocando pelo arquivo.
        if let (Some(i), Some(path)) = (self.active_station_idx, prev_track) {
            if let Some(pos) = self.stations[i].tracks.iter().position(|t| t.path == path) {
                self.track_index = pos;
            }
        }
        // Guardava indices da lista antiga de estacoes.
        self.neighbor_memory.clear();
        if prev_id.is_some() && self.active_station_idx.is_none() {
            // A pasta da estacao que tocava foi apagada: sem isto a musica seguia sem dono.
            self.stop_playback(true);
        }
        // Force header & tile surfaces to refresh cleanly
        self.last_header_key.clear();
        for k in &mut self.last_tile_keys {
            k.clear();
        }
        unpacked
    }

    fn categories_list(&self) -> Vec<String> {
        let mut cats = vec!["Todas".to_string()];
        for st in &self.stations {
            if !st.category.is_empty() && !cats.iter().any(|c| c == &st.category) {
                cats.push(st.category.clone());
            }
        }
        cats
    }

    /// Re-renders ONLY the UI canvases whose visual inputs actually changed since last publish.
    fn sync_ui_surfaces(&mut self) {
        // 1. Hero canvas (layout B2): cover, what is playing, power, questions, car buttons
        let categories = self.categories_list();
        if self.active_category >= categories.len() {
            self.active_category = 0;
        }
        let extra_status = |i: usize| -> (&'static str, &'static str) {
            match i {
                0 => if self.ui_wx_boost { ("on", "Ligado") } else { ("off", "Desligado") },
                1 => if self.ui_storm_sky { ("on", "Ligado") } else { ("off", "Desligado") },
                2 => if self.ui_no_heat_haze { ("on", "Ligado") } else { ("off", "Desligado") },
                3 => if self.ui_menu_music { ("on", "Ligado") } else { ("off", "Desligado") },
                4 => if self.ui_varied_login { ("on", "Ligado") } else { ("off", "Desligado") },
                5 => match self.ui_immersion_mode.as_str() {
                    "all" => ("on", "Tudo ligado"),
                    "no_rumble" => ("mid", "Sem tremor"),
                    _ => ("off", "Desligado"),
                },
                6 => match self.ui_smart_trunk_mode.as_str() {
                    "auto" => ("on", "Automático"),
                    "manual" => ("mid", "Manual"),
                    _ => ("off", "Desligado"),
                },
                _ => self
                    .mod_cards
                    .get(i - EXTRAS_ITEMS.len())
                    .map(|m| (m.tone, m.status))
                    .unwrap_or(("off", "Desligado")),
            }
        };
        let extra_spec = |i: usize| -> ExtraSpec<'_> {
            match i.checked_sub(EXTRAS_ITEMS.len()).and_then(|m| self.mod_cards.get(m)) {
                Some(m) => ExtraSpec {
                    key: "",
                    art: m.art,
                    tag: m.tag,
                    title: &m.title,
                    short_desc: &m.short,
                    full_desc: &m.full,
                    accent_hex: "#ff2a6d",
                },
                None => {
                    let e = &EXTRAS_ITEMS[i.min(EXTRAS_ITEMS.len() - 1)];
                    ExtraSpec { ..*e }
                }
            }
        };
        let extras_total = EXTRAS_ITEMS.len() + self.mod_cards.len();
        let extras_active_count = (0..EXTRAS_ITEMS.len()).filter(|&i| extra_status(i).0 != "off").count()
            + self.mod_cards.iter().filter(|m| m.enabled).count();
        let ex_idx = self.extras_idx.min(extras_total - 1);
        let ex_spec = extra_spec(ex_idx);
        let (ex_tone, ex_status) = extra_status(ex_idx);
        {
            let active_st = self.active_station_idx.and_then(|i| self.stations.get(i));
            let active_id = active_st.map(|s| s.id.as_str()).unwrap_or("");
            let header_key = format!(
                "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                self.f3_section,
                ex_idx,
                extras_total,
                extras_active_count,
                ex_tone,
                ex_status,
                self.ui_smart_trunk_mode,
                self.wheel_mode,
                self.cover_epoch,
                active_id,
                self.current_title,
                self.current_artist,
                self.mod_enabled,
                self.car_only,
                self.mission_original_sound,
                self.car_voices,
                self.dj_enabled,
                self.user_paused,
                self.auto_paused,
                self.is_vinheta,
                self.wheel_slots.join(","),
                self.stations.len(),
            );
            if header_key != self.last_header_key {
                let mut slots: Vec<HeroSlot<'_>> = Vec::with_capacity(4);
                for i in 0..4 {
                    let sid = self.wheel_slots.get(i).map(String::as_str).unwrap_or("");
                    match self.stations.iter().position(|s| !sid.is_empty() && s.id == sid) {
                        Some(si) => slots.push(HeroSlot {
                            cover: self.station_covers.get(si).and_then(|c| c.as_ref()),
                            accent_hex: &self.stations[si].accent,
                            filled: true,
                            is_playing: self.active_station_idx == Some(si),
                        }),
                        None => slots.push(HeroSlot {
                            cover: None,
                            accent_hex: "#71717a",
                            filled: false,
                            is_playing: false,
                        }),
                    }
                }
                let active_cover = self
                    .active_station_idx
                    .and_then(|i| self.station_covers.get(i))
                    .and_then(|c| c.as_ref());
                let rgba = render_header(&HeaderRenderArgs {
                    f3_section: &self.f3_section,
                    extras_active_count,
                    extras_total,
                    selected_extra_key: ex_spec.key,
                    selected_extra_title: ex_spec.title,
                    selected_extra_desc: ex_spec.full_desc,
                    selected_extra_status: ex_status,
                    selected_extra_tone: ex_tone,
                    selected_extra_accent: ex_spec.accent_hex,
                    selected_extra_art: ex_spec.art,
                    mod_enabled: self.mod_enabled,
                    car_only: self.car_only,
                    mission_original_sound: self.mission_original_sound,
                    car_voices: self.car_voices,
                    wheel_mode: &self.wheel_mode,
                    active_is_live: active_st.map(|s| s.is_live).unwrap_or(false),
                    dj_enabled: self.dj_enabled,
                    active_cover,
                    active_name: active_st.map(|s| s.name.as_str()),
                    active_accent_hex: active_st.map(|s| s.accent.as_str()).unwrap_or("#ff2a6d"),
                    track_title: &self.current_title,
                    track_artist: &self.current_artist,
                    paused: self.user_paused,
                    auto_paused: self.auto_paused,
                    is_vinheta: self.is_vinheta,
                    slots: &slots,
                    shown_count: stations_shown_in_mode(
                        &self.wheel_mode,
                        self.stations.iter().map(|s| s.is_live),
                    )
                    .len(),
                });
                let _ = write_header_surface(&rgba);
                self.last_header_key = header_key;
            }
        }

        // 2. Station Tile cards (dynamic window of up to 12 slots) OR Extras cards (slots 0..6, so a pagina na tela)
        if self.f3_section == "extras" {
            let page = ex_idx / EXTRAS_PER_PAGE;
            for slot in 0..EXTRAS_PER_PAGE {
                let i = page * EXTRAS_PER_PAGE + slot;
                if i >= extras_total {
                    break;
                }
                let (tone, status) = extra_status(i);
                let spec = extra_spec(i);
                let tile_key = format!("extra|{}|{}|{}|{}|{}", self.cover_epoch, i, spec.title, tone, status);
                if tile_key != self.last_tile_keys[slot] {
                    let rgba = render_extra_card(&ExtraCardRenderArgs { spec: &spec, tone, status });
                    let _ = write_tile_surface(slot, &rgba);
                    self.last_tile_keys[slot] = tile_key;
                }
            }
            crate::bridge::EXTRAS_TOTAL.store(extras_total, std::sync::atomic::Ordering::Release);
            crate::bridge::EXTRAS_PAGE.store(page, std::sync::atomic::Ordering::Release);
        } else {
        // Nenhuma pagina de Extras pintada: o Luau espera a proxima em vez de mostrar capa de radio.
        crate::bridge::EXTRAS_PAGE.store(usize::MAX, std::sync::atomic::Ordering::Release);
        let shown = stations_shown_in_mode(&self.wheel_mode, self.stations.iter().map(|s| s.is_live));
        let st_cats: Vec<&str> = shown.iter().map(|&i| self.stations[i].category.as_str()).collect();
        let window: Vec<(usize, usize)> = compute_visible_tile_slots(
            &st_cats,
            self.active_category,
            self.grid_scroll_row,
            MAX_TILE_SLOTS,
        )
        .into_iter()
        .map(|(slot, pos)| (slot, shown[pos]))
        .collect();
        for st in &mut self.stations {
            st.cover_slot = None;
        }
        for &(slot, sidx) in &window {
            self.stations[sidx].cover_slot = Some(slot);
        }
        for &(slot, sidx) in &window {
            let st = &self.stations[sidx];
            let is_active = self.active_station_idx == Some(sidx);
            let is_paused = is_active && (self.user_paused || self.auto_paused);
            let saved_pos = self
                .persisted
                .progress
                .get(&st.id)
                .map(|p| p.position_secs)
                .unwrap_or(0.0);
            let saved_sec = saved_pos.round() as u64;
            // So no modo "4 radios" o numero ajuda; nos outros todas entram e o selo so polui.
            let wheel_slot = if self.wheel_mode == "quatro" {
                self.wheel_slots.iter().position(|id| id == &st.id).map(|p| p + 1)
            } else {
                None
            };

            let tile_key = format!(
                "{}|{}|{}|{}|{:?}|{}|{}|{}|{}|{}|{}|{}|{:?}",
                self.cover_epoch,
                st.id,
                st.name,
                st.badge,
                st.mode,
                st.subtitle,
                st.accent,
                st.tracks.len(),
                st.vinhetas.len(),
                saved_sec,
                is_active,
                is_paused,
                wheel_slot,
            );
            if tile_key != self.last_tile_keys[slot] {
                let cover = self.station_covers.get(sidx).and_then(|c| c.as_ref());
                let rgba = render_tile_card(&TileRenderArgs {
                    cover,
                    name: &st.name,
                    subtitle: &st.subtitle,
                    badge: &st.badge,
                    mode: st.mode,
                    accent_hex: &st.accent,
                    is_live: st.is_live,
                    track_count: if st.is_live { 1 } else { st.tracks.len() },
                    vinheta_count: st.vinhetas.len(),
                    saved_pos,
                    is_active,
                    is_paused,
                    wheel_slot,
                });
                let _ = write_tile_surface(slot, &rgba);
                self.last_tile_keys[slot] = tile_key;
            }
        }
        } // end radio tile rendering

        // 2b. Favorite / Replace Car Slot Modal (560 x 392)
        if self.modal_open {
            if let Some(target_id) = self.modal_target.as_deref() {
                if let Some((t_idx, t_st)) = self
                    .stations
                    .iter()
                    .enumerate()
                    .find(|(_, s)| s.id == target_id)
                {
                    let modal_key = format!(
                        "{}|{}|{}|{}",
                        self.cover_epoch,
                        t_st.id,
                        self.modal_idx,
                        self.wheel_slots.join(","),
                    );
                    if modal_key != self.last_modal_key {
                        let t_cur_slot = self
                            .wheel_slots
                            .iter()
                            .position(|id| id == &t_st.id)
                            .map(|p| p + 1);
                        let t_cover = self.station_covers.get(t_idx).and_then(|c| c.as_ref());
                        let mut slots_ui: Vec<SlotModalItem<'_>> = Vec::with_capacity(4);
                        for slot_i in 0..4 {
                            let sid = self
                                .wheel_slots
                                .get(slot_i)
                                .map(String::as_str)
                                .unwrap_or("");
                            let found = self
                                .stations
                                .iter()
                                .enumerate()
                                .find(|(_, s)| s.id == sid);
                            if let Some((s_idx, s_st)) = found {
                                slots_ui.push(SlotModalItem {
                                    slot_num: slot_i + 1,
                                    station_name: &s_st.name,
                                    subtitle: &s_st.subtitle,
                                    cover: self.station_covers.get(s_idx).and_then(|c| c.as_ref()),
                                    accent_hex: &s_st.accent,
                                    is_same_as_target: s_st.id == t_st.id,
                                });
                            } else {
                                slots_ui.push(SlotModalItem {
                                    slot_num: slot_i + 1,
                                    station_name: "(Vazio)",
                                    subtitle: "",
                                    cover: None,
                                    accent_hex: "#71717a",
                                    is_same_as_target: false,
                                });
                            }
                        }
                        let rgba = render_slot_modal(&SlotModalRenderArgs {
                            target_name: &t_st.name,
                            target_cover: t_cover,
                            target_accent_hex: &t_st.accent,
                            target_current_slot: t_cur_slot,
                            selected_slot: self.modal_idx.clamp(1, 4),
                            slots: &slots_ui,
                        });
                        let _ = write_modal_surface(&rgba);
                        self.last_modal_key = modal_key;
                    }
                }
            }
        }

        // 3. Footer canvas: progress, volume, keys (changes once per second while playing)
        let active_is_live = self
            .active_station_idx
            .and_then(|i| self.stations.get(i))
            .map(|s| s.is_live)
            .unwrap_or(false);
        let elapsed = self.current_elapsed();
        let has_track = self.active_station_idx.is_some();
        let vol_pct = (self.volume.clamp(0.0, 1.0) * 100.0).round() as u32;
        let footer_key = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}",
            self.f3_section,
            self.wheel_mode,
            has_track,
            active_is_live,
            elapsed.floor() as u64,
            self.current_duration.round() as u64,
            vol_pct,
            self.last_error.as_deref().unwrap_or(""),
        );
        if footer_key != self.last_footer_key {
            let rgba = render_footer(&FooterRenderArgs {
                has_track,
                is_live: active_is_live,
                elapsed,
                duration: self.current_duration,
                volume: self.volume,
                pick_slots: self.wheel_mode == "quatro",
                extras_mode: self.f3_section == "extras",
                error: self.last_error.as_deref(),
            });
            let _ = write_footer_surface(&rgba);
            self.last_footer_key = footer_key;
        }
    }

    fn snapshot(&self) -> PlaybackSnapshot {
        let active = self.active_station_idx.and_then(|i| self.stations.get(i));
        let has_audio = self.sink.as_ref().map(|s| !s.empty()).unwrap_or(false)
            || self.vinheta_sink.as_ref().map(|s| !s.empty()).unwrap_or(false);
        let playing = active.is_some()
            && !self.is_effectively_paused()
            && has_audio;

        let summaries: Vec<StationSummary> = self
            .stations
            .iter()
            .map(|st| {
                let saved = self.persisted.progress.get(&st.id);
                StationSummary {
                    id: st.id.clone(),
                    name: st.name.clone(),
                    subtitle: st.subtitle.clone(),
                    badge: st.badge.clone(),
                    category: st.category.clone(),
                    club: st.club,
                    wheel: st.wheel,
                    mode: st.mode,
                    accent: st.accent.clone(),
                    cover_slot: st.cover_slot,
                    is_live: st.is_live,
                    track_count: if st.is_live { 1 } else { st.tracks.len() },
                    vinheta_count: st.vinhetas.len(),
                    saved_track: saved.map(|p| p.track_index).unwrap_or(0),
                    saved_pos: saved.map(|p| p.position_secs).unwrap_or(0.0),
                }
            })
            .collect();

        let obs = native_meta::latest_observed_receiver();
        let we = native_meta::latest_world_emitter();
        let (snap_title, snap_artist) =
            if self.is_vinheta && self.waiting_next_track_for_vinheta && !self.vinheta_title.is_empty() {
                if self.vinheta_is_podcast_intro {
                    (
                        self.vinheta_title.clone(),
                        active.map(|s| s.name.clone()).unwrap_or_default(),
                    )
                } else {
                    (self.vinheta_title.clone(), String::new())
                }
            } else {
                (self.current_title.clone(), self.current_artist.clone())
            };
        PlaybackSnapshot {
            active_station: active.map(|s| s.id.clone()),
            active_name: active.map(|s| s.name.clone()),
            active_mode: active.map(|s| s.mode),
            active_accent: active.map(|s| s.accent.clone()),
            active_cover_slot: active.and_then(|s| s.cover_slot),
            playing,
            paused: self.user_paused,
            auto_paused: self.auto_paused,
            is_vinheta: self.is_vinheta,
            mission_active: native_meta::is_mission_active(),
            clubs_gen: self.clubs_gen,
            track_title: snap_title,
            track_artist: snap_artist,
            obs_lo: obs.lo,
            obs_hi: obs.hi,
            obs_station_hash: obs.station_hash,
            obs_seq: obs.seq,
            we_id: we.emitter_id,
            we_station_hash: we.station_hash,
            we_x: we.x,
            we_y: we.y,
            we_z: we.z,
            we_vol: we.eff_vol,
            we_indoor: we.is_indoor,
            we_seq: we.seq,
            we_vt_kind: we.vt_kind,
            we_lpf_hz: we.lpf_hz,
            we_hpf_hz: we.hpf_hz,
            we_env_wet: we.env_wet,
            we_occ_pct: we.occ_pct,
            we_eq0_hz: we.eq0_hz,
            we_eq0_db: we.eq0_db,
            we_eq0_q: we.eq0_q,
            we_eq1_hz: we.eq1_hz,
            we_eq1_db: we.eq1_db,
            we_eq1_q: we.eq1_q,
            track_index: self.track_index,
            track_count: active.map(|s| s.tracks.len()).unwrap_or(0),
            elapsed: self.current_elapsed(),
            duration: self.current_duration,
            volume: self.volume,
            duck: self.duck,
            stations_dir: self.stations_dir.to_string_lossy().to_string(),
            error: self.last_error.clone(),
            stations: summaries,
        }
    }

    fn apply_cmd(&mut self, cmd: PlayerCmd) -> bool {
        let reset_hb = matches!(
            cmd,
            PlayerCmd::Select { .. }
                | PlayerCmd::PlayTrack { .. }
                | PlayerCmd::Next
                | PlayerCmd::Prev
                | PlayerCmd::StepDelta { .. }
                | PlayerCmd::Seek { .. }
                | PlayerCmd::TogglePause
                | PlayerCmd::Stop
        );
        match cmd {
            PlayerCmd::Shutdown => return false,
            PlayerCmd::Sync => {}
            PlayerCmd::SetUiScale { scale, tile } => {
                use crate::ui_render::{set_tile_px, set_ui_ss_milli, tile_px, ui_ss_milli};
                if scale.is_finite() && scale > 0.0 {
                    let before = (ui_ss_milli(), tile_px());
                    set_ui_ss_milli((scale * 1000.0).round() as u32);
                    if let Some(t) = tile {
                        set_tile_px(t);
                    }
                    if before != (ui_ss_milli(), tile_px()) {
                        // Redesenha tudo no novo tamanho.
                        self.last_header_key.clear();
                        self.last_footer_key.clear();
                        self.last_modal_key.clear();
                        for k in &mut self.last_tile_keys {
                            k.clear();
                        }
                        self.mark_state_dirty();
                    }
                }
            }
            PlayerCmd::Rescan => {
                let unpacked = self.rescan();
                let msg = if unpacked > 0 {
                    format!("{unpacked} pack(s) instalados + pastas atualizadas!")
                } else {
                    "Pastas de estações atualizadas!".to_string()
                };
                self.render_custom_toast("ViceWaves", &msg, Some("#22c55e"));
            }
            PlayerCmd::Select {
                station,
                toggle,
                after_current,
            } => self.select_station(&station, toggle, after_current),
            PlayerCmd::PlayTrack {
                station,
                track_query,
                start_secs,
            } => self.play_specific_track(&station, &track_query, start_secs),
            PlayerCmd::UpsertClub { club } => {
                crate::stations::upsert_club_in_json(&self.scripts_dir, &self.stations_dir, club);
                self.clubs_gen = self.clubs_gen.wrapping_add(1);
            }
            PlayerCmd::RemoveClub {
                x,
                y,
                z,
                interior_id,
            } => {
                crate::stations::remove_club_in_json(
                    &self.scripts_dir,
                    &self.stations_dir,
                    x,
                    y,
                    z,
                    interior_id,
                );
                self.clubs_gen = self.clubs_gen.wrapping_add(1);
            }
            PlayerCmd::Stop => self.stop_playback(true),
            PlayerCmd::TogglePause => self.toggle_pause(),
            PlayerCmd::Next => {
                self.forced_next_track = None;
                self.podcast_pending_episode = None;
                self.clear_vinheta();
                self.note_skipped();
                self.quick_start = true;
                self.step_track(true, false);
                self.quick_start = false;
            }
            PlayerCmd::Prev => {
                self.forced_next_track = None;
                self.podcast_pending_episode = None;
                self.clear_vinheta();
                self.quick_start = true;
                self.step_track(false, false);
                self.quick_start = false;
            }
            PlayerCmd::StepDelta { delta } => {
                self.forced_next_track = None;
                self.podcast_pending_episode = None;
                self.clear_vinheta();
                self.note_skipped();
                self.quick_start = true;
                self.step_track_by(delta, false);
                self.quick_start = false;
            }
            PlayerCmd::Seek { delta } => self.seek_delta(delta),
            PlayerCmd::Volume { value } => {
                self.volume = value.clamp(0.0, 1.0);
                self.apply_volume();
                self.mark_state_dirty();
            }
            PlayerCmd::PadKind { value } => {
                if crate::ui_render::set_pad_kind(value) {
                    self.last_header_key.clear();
                    self.last_footer_key.clear();
                    self.last_modal_key.clear();
                }
            }
            PlayerCmd::WheelVolume { value } => {
                if value.is_finite() {
                    self.wheel_volume = value.clamp(0.0, 1.0);
                    publish_wheel_volume(self.wheel_volume);
                    self.apply_volume();
                    self.mark_state_dirty();
                }
            }
            PlayerCmd::SetDuck {
                factor,
                auto_pause,
                game_paused,
                car_only,
                pan,
                muffle,
                acoustic_mode,
                reverb,
                native_lpf,
                native_hpf,
                fm_static,
                eq0_hz,
                eq0_db,
                eq0_q,
                eq1_hz,
                eq1_db,
                eq1_q,
                native_lq,
                native_hq,
            } => {
                self.last_native_q = (native_lq, native_hq);
                self.set_duck(
                factor,
                auto_pause,
                game_paused,
                car_only,
                pan,
                muffle,
                acoustic_mode,
                reverb,
                native_lpf,
                native_hpf,
                fm_static,
                (
                    eq0_hz,
                    eq0_db,
                    if eq0_q > 0.1 { eq0_q } else { 1.0 },
                    eq1_hz,
                    eq1_db,
                    if eq1_q > 0.1 { eq1_q } else { 1.0 },
                ),
            )
            }
            PlayerCmd::SetContext {
                hour,
                rain,
                speed_kmh,
                wanted,
                in_vehicle,
                in_club,
                vehicle_model,
                vehicle_id,
                vehicle_is_rare,
                airborne,
                stunt_jump,
                slow_mo,
                crash_pulse,
                speaker_active,
                headphones_active,
                dialogue,
            } => self.set_context(GameContext {
                hour,
                rain,
                speed_kmh,
                wanted,
                in_vehicle,
                in_club,
                vehicle_model,
                vehicle_id,
                vehicle_is_rare,
                airborne,
                stunt_jump,
                slow_mo,
                crash_pulse,
                speaker_active,
                headphones_active,
                dialogue,
            }),
            PlayerCmd::SetMode { car_only, notify } => {
                self.car_only = car_only;
                if notify {
                    let msg = if car_only {
                        "Modo: Tocar apenas no carro"
                    } else {
                        "Modo: Fone (toca no carro e a pé)"
                    };
                    self.render_custom_toast("ViceWaves", msg, Some("#38bdf8"));
                }
            }
            PlayerCmd::SetMenuMusic { enabled } => {
                self.keep_playing_in_menu = enabled;
                if enabled && self.vm_suspended_paused {
                    self.vm_suspended_paused = false;
                    self.menu_duck_active = true;
                    if let Some(sidx) = self.active_station_idx {
                        if let Some(Some(clock)) = self.radio_clocks.get_mut(sidx) {
                            if let Some(p_el) = clock.paused_elapsed.take() {
                                clock.track_started_at = Instant::now()
                                    .checked_sub(Duration::from_secs_f64(p_el))
                                    .unwrap_or_else(Instant::now);
                            }
                        }
                    }
                    self.sync_spatial_controls();
                    self.sync_all_sink_pause_states();
                } else if !enabled && self.menu_duck_active {
                    self.menu_duck_active = false;
                    self.vm_suspended_paused = true;
                    if !self.game_paused {
                        if let Some(sidx) = self.active_station_idx {
                            let cur_el = self.current_elapsed();
                            if let Some(Some(clock)) = self.radio_clocks.get_mut(sidx) {
                                clock.paused_elapsed = Some(cur_el);
                            }
                        }
                    }
                    self.sync_spatial_controls();
                    self.sync_all_sink_pause_states();
                }
            }
            PlayerCmd::SetWeatherFx {
                storm_sky,
                no_heat_haze,
            } => {
                crate::native_meta::set_weather_fx(storm_sky, no_heat_haze);
            }
            PlayerCmd::ToggleSmartRadio { notify } => {
                self.smart_radio_enabled = !self.smart_radio_enabled;
                self.persisted.smart_radio_enabled = self.smart_radio_enabled;
                self.smart_cfg.enabled = self.smart_radio_enabled;
                save_smart_radio_config(&self.stations_dir, &self.smart_cfg);
                if !self.smart_radio_enabled {
                    self.queued_smart_scene = None;
                }
                self.mark_state_dirty();
                if notify {
                    let (msg, accent) = if self.smart_radio_enabled {
                        ("Rádio Inteligente: Suave (Ativado)", "#22c55e")
                    } else {
                        ("Rádio Inteligente: Desligado", "#f59e0b")
                    };
                    self.render_custom_toast("ViceWaves [I]", msg, Some(accent));
                }
            }
            PlayerCmd::Feel { on } => FEEL_ON.store(on, Ordering::Relaxed),
            PlayerCmd::WeatherTalk { topic, secs } => {
                self.pending_talk = (secs.is_finite() && secs > 0.0 && !topic.is_empty())
                    .then(|| (topic, self.now_secs() + f64::from(secs.min(600.0))));
            }
            PlayerCmd::NeighborPlay { key, x, y, station } => {
                self.neighbor_at = x.zip(y);
                self.neighbor_fix(&key, station.as_deref());
                if !self.mod_enabled {
                    self.neighbor_sink = None;
                    self.neighbor_key = None;
                    self.neighbor_stop_at = None;
                    return true;
                }
                self.neighbor_last_cmd = self.now_secs();
                let same = self.neighbor_key.as_deref() == Some(key.as_str()) && self.neighbor_sink.is_some();
                if same {
                    self.neighbor_stop_at = None;
                } else {
                    self.neighbor_sink = None;
                    self.neighbor_start(&key);
                }
            }
            PlayerCmd::CarWear { rattle, wind } => {
                let safe = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
                self.last_wear = (safe(rattle), safe(wind));
                self.sync_spatial_controls();
            }
            PlayerCmd::RadioZap { force } => {
                let podcast = self
                    .active_station_idx
                    .and_then(|i| self.stations.get(i))
                    .is_none_or(|s| s.mode != StationMode::Radio);
                if self.mod_enabled && !podcast && force.is_finite() && force > 0.0 {
                    self.spatial.zap(force);
                    self.outgoing_spatial.zap(force);
                }
            }
            PlayerCmd::CarCrash { force } => {
                self.last_crash_at_secs = self.now_secs();
                let podcast = self
                    .active_station_idx
                    .and_then(|i| self.stations.get(i))
                    .is_none_or(|s| s.mode != StationMode::Radio);
                if self.mod_enabled && !podcast && force.is_finite() && force > 0.0 {
                    self.spatial.crash(force);
                    self.outgoing_spatial.crash(force);
                }
            }
            PlayerCmd::CarEars { x, y, z, own } => {
                crate::carros::set_ears(x, y, z);
                crate::carros::set_own(&own);
            }
            PlayerCmd::NeighborSpatial { gain, pan, muffle, mode, lpf, hpf, q, eq } => {
                if !self.mod_enabled {
                    self.neighbor_sink = None;
                    self.neighbor_key = None;
                    self.neighbor_stop_at = None;
                    return true;
                }
                self.neighbor_last_cmd = self.now_secs();
                let (mode, top) = if mode == 6 { (6, 1.0) } else { (0, 0.5) };
                self.neighbor_spatial.set_native_filters(lpf, hpf);
                self.neighbor_spatial.set_native_q(q);
                self.neighbor_spatial.set_native_eq(eq);
                self.neighbor_spatial
                    .set_full(pan, muffle.clamp(0.0, 0.95), gain.clamp(0.0, top), mode, 0.0);
            }
            PlayerCmd::NeighborStop => {
                if self.neighbor_sink.is_some() && self.neighbor_stop_at.is_none() {
                    let (pan, muffle, _, mode, _) = self.neighbor_spatial.load_full();
                    self.neighbor_spatial.set_full(pan, muffle, 0.0, mode, 0.0);
                    self.neighbor_stop_at = Some(self.now_secs() + 1.0);
                }
            }
            PlayerCmd::ToggleDj { notify } => {
                self.dj_enabled = !self.dj_enabled;
                self.persisted.dj_enabled = self.dj_enabled;
                self.mark_state_dirty();
                if notify {
                    let (msg, accent) = if self.dj_enabled {
                        ("DJ falando entre as músicas", "#22c55e")
                    } else {
                        ("DJ calado: só música", "#f59e0b")
                    };
                    self.render_custom_toast("ViceWaves [D]", msg, Some(accent));
                }
            }
            PlayerCmd::ToggleRareVehicle { model, label } => {
                let added = toggle_rare_vehicle_model(&mut self.smart_cfg, &model);
                save_smart_radio_config(&self.stations_dir, &self.smart_cfg);
                let disp = if label.trim().is_empty() { model.trim() } else { label.trim() };
                let (title, msg, accent) = if added {
                    ("Carro Raro Salvo [R]", format!("{disp} agora toca som de corrida!"), "#ff2e93")
                } else {
                    ("Carro Raro Removido [R]", format!("{disp} voltou para carro comum"), "#94a3b8")
                };
                self.render_custom_toast(title, &msg, Some(accent));
            }
            PlayerCmd::ReloadScript => {
                let path = self.scripts_dir.join("vicewaves.luau");
                match std::fs::read(&path) {
                    Ok(mut bytes) => {
                        // Muda so uma quebra de linha no fim, para o VISE ver o arquivo como novo.
                        if bytes.ends_with(b"\n\n") {
                            bytes.pop();
                        } else {
                            bytes.push(b'\n');
                        }
                        let _ = std::fs::write(&path, &bytes);
                    }
                    Err(_) => {}
                }
            }
            PlayerCmd::SetEnabled { enabled, notify } => {
                self.mod_enabled = enabled;
                // Mod desligado = boate original: luzes e teloes tambem voltam ao jogo.
                native_meta::set_club_visuals_enabled(enabled);
                if !enabled {
                    self.stop_playback(true);
                    native_meta::set_mute_stock_radio(false);
                    native_meta::set_mute_world_emitters(false);
                    native_meta::set_dynamic_label_hashes(0, 0);
                    // Roda volta ao original: nenhuma vaga do jogo segue com metadado nosso.
                    native_meta::set_wheel_hashes(&[]);
                    native_meta::set_wheel_pic_overrides(&[]);
                    native_meta::set_metadata_state(false, 0);
                }
                if notify {
                    if enabled {
                        self.render_custom_toast(
                            "ViceWaves LIGADO",
                            "Rádios do mod • Ctrl+F3 desliga",
                            Some("#22c55e"),
                        );
                    } else {
                        self.render_custom_toast(
                            "ViceWaves DESLIGADO",
                            "Rádios originais do jogo • Ctrl+F3 liga",
                            Some("#f59e0b"),
                        );
                    }
                }
            }
            PlayerCmd::SetCategory { index } => {
                self.active_category = index;
                self.grid_scroll_row = 0;
            }
            PlayerCmd::SetScroll { row } => {
                self.grid_scroll_row = row;
            }
            PlayerCmd::SetWheelMeta {
                hashes,
                pic_binds,
                active_hash,
                song_hash,
                artist_hash,
                mute_stock,
                mute_world_emitters,
            } => {
                if let Some(h) = hashes {
                    native_meta::set_wheel_hashes(&h);
                }
                if let Some(pb) = pic_binds {
                    let pairs = native_meta::parse_wheel_pic_binds(&pb);
                    native_meta::set_wheel_pic_overrides(&pairs);
                }
                if let Some(ah) = active_hash {
                    let has_track = self.active_station_idx.is_some() && !self.current_title.is_empty();
                    native_meta::set_metadata_state(has_track, ah);
                }
                if let (Some(sh), Some(arh)) = (song_hash, artist_hash) {
                    native_meta::set_dynamic_label_hashes(sh, arh);
                }
                if let Some(m) = mute_stock {
                    native_meta::set_mute_stock_radio(m);
                }
                if let Some(mw) = mute_world_emitters {
                    native_meta::set_mute_world_emitters(mw);
                }
            }
            PlayerCmd::ToggleMod { idx } => {
                if let Some(card) = self.mod_cards.get(idx).cloned() {
                    let result = crate::mods::set_enabled(&self.scripts_dir, &card, !card.enabled);
                    self.mod_cards = crate::mods::scan(&self.scripts_dir, &self.loaded_mod_plugins);
                    let (msg, accent) = match result {
                        Ok(()) => (
                            self.mod_cards.get(idx).map(|m| m.status).unwrap_or("").to_string(),
                            if card.enabled { "#94a3b8" } else { "#22c55e" },
                        ),
                        Err(e) => (format!("Não deu para mudar: {e}"), "#f59e0b"),
                    };
                    self.render_custom_toast_p(&card.title, &msg, Some(accent), None);
                }
            }
            PlayerCmd::ShowToast {
                title,
                subtitle,
                accent,
                progress,
            } => {
                self.render_custom_toast_p(&title, &subtitle, accent.as_deref(), progress);
            }
            PlayerCmd::SetUiState {
                wheel_slots,
                modal_open,
                modal_target,
                modal_idx,
                mission_sound,
                car_voices,
                wheel_mode,
                f3_section,
                extras_idx,
                wx_boost,
                storm_sky,
                no_heat_haze,
                menu_music,
                varied_login,
                immersion_mode,
                smart_trunk_mode,
            } => {
                if let Some(ms) = mission_sound {
                    self.mission_original_sound = ms;
                }
                if let Some(v) = car_voices {
                    self.car_voices = v;
                }
                if let Some(wm) = wheel_mode {
                    self.wheel_mode = wm;
                }
                if let Some(sec) = f3_section {
                    if sec == "extras" && self.f3_section != "extras" {
                        self.mod_cards = crate::mods::scan(&self.scripts_dir, &self.loaded_mod_plugins);
                    }
                    self.f3_section = if sec == "extras" { "extras".to_string() } else { "radio".to_string() };
                }
                if let Some(ei) = extras_idx {
                    self.extras_idx = ei.min(EXTRAS_ITEMS.len() + self.mod_cards.len() - 1);
                }
                if let Some(v) = wx_boost {
                    self.ui_wx_boost = v;
                }
                if let Some(v) = storm_sky {
                    self.ui_storm_sky = v;
                }
                if let Some(v) = no_heat_haze {
                    self.ui_no_heat_haze = v;
                }
                if let Some(v) = menu_music {
                    self.ui_menu_music = v;
                }
                if let Some(v) = varied_login {
                    self.ui_varied_login = v;
                }
                if let Some(v) = immersion_mode {
                    self.ui_immersion_mode = v;
                }
                if let Some(v) = smart_trunk_mode {
                    self.ui_smart_trunk_mode = v;
                }
                if let Some(ws) = wheel_slots {
                    self.wheel_slots = ws;
                }
                if let Some(mo) = modal_open {
                    self.modal_open = mo;
                }
                if let Some(mt) = modal_target {
                    self.modal_target = if mt.is_empty() { None } else { Some(mt) };
                }
                if let Some(mi) = modal_idx {
                    self.modal_idx = mi.clamp(1, 4);
                }
            }
        }
        if reset_hb {
            self.last_heartbeat = self
                .spatial
                .load_heartbeat()
                .wrapping_add(self.vinheta_spatial.load_heartbeat());
            self.last_heartbeat_at = Instant::now();
        }
        true
    }
}

fn coalesce_cmd_batch(batch: Vec<PlayerCmd>) -> Vec<PlayerCmd> {
    if batch.len() <= 1 {
        return batch;
    }

    let last_duck_idx = batch.iter().rposition(|c| matches!(c, PlayerCmd::SetDuck { .. }));
    let last_ctx_idx = batch.iter().rposition(|c| matches!(c, PlayerCmd::SetContext { .. }));
    let last_ui_idx = batch.iter().rposition(|c| matches!(c, PlayerCmd::SetUiState { .. }));

    let mut merged_wheel_slots: Option<Vec<String>> = None;
    let mut merged_modal_open: Option<bool> = None;
    let mut merged_modal_target: Option<String> = None;
    let mut merged_modal_idx: Option<usize> = None;
    let mut merged_mission_sound: Option<bool> = None;
    let mut merged_car_voices: Option<bool> = None;
    let mut merged_wheel_mode: Option<String> = None;
    let mut merged_f3_section: Option<String> = None;
    let mut merged_extras_idx: Option<usize> = None;
    let mut merged_wx_boost: Option<bool> = None;
    let mut merged_storm_sky: Option<bool> = None;
    let mut merged_no_heat_haze: Option<bool> = None;
    let mut merged_menu_music: Option<bool> = None;
    let mut merged_varied_login: Option<bool> = None;
    let mut merged_immersion_mode: Option<String> = None;
    let mut merged_smart_trunk_mode: Option<String> = None;
    for cmd in &batch {
        if let PlayerCmd::SetUiState {
            wheel_slots,
            modal_open,
            modal_target,
            modal_idx,
            mission_sound,
            car_voices,
            wheel_mode,
            f3_section,
            extras_idx,
            wx_boost,
            storm_sky,
            no_heat_haze,
            menu_music,
            varied_login,
            immersion_mode,
            smart_trunk_mode,
        } = cmd
        {
            if mission_sound.is_some() {
                merged_mission_sound = *mission_sound;
            }
            if car_voices.is_some() {
                merged_car_voices = *car_voices;
            }
            if wheel_mode.is_some() {
                merged_wheel_mode = wheel_mode.clone();
            }
            if f3_section.is_some() {
                merged_f3_section = f3_section.clone();
            }
            if extras_idx.is_some() {
                merged_extras_idx = *extras_idx;
            }
            if wx_boost.is_some() {
                merged_wx_boost = *wx_boost;
            }
            if storm_sky.is_some() {
                merged_storm_sky = *storm_sky;
            }
            if no_heat_haze.is_some() {
                merged_no_heat_haze = *no_heat_haze;
            }
            if menu_music.is_some() {
                merged_menu_music = *menu_music;
            }
            if varied_login.is_some() {
                merged_varied_login = *varied_login;
            }
            if immersion_mode.is_some() {
                merged_immersion_mode = immersion_mode.clone();
            }
            if smart_trunk_mode.is_some() {
                merged_smart_trunk_mode = smart_trunk_mode.clone();
            }
            if wheel_slots.is_some() {
                merged_wheel_slots = wheel_slots.clone();
            }
            if modal_open.is_some() {
                merged_modal_open = *modal_open;
            }
            if modal_target.is_some() {
                merged_modal_target = modal_target.clone();
            }
            if modal_idx.is_some() {
                merged_modal_idx = *modal_idx;
            }
        }
    }

    let last_tune_idx = batch.iter().rposition(|c| {
        matches!(
            c,
            PlayerCmd::Select {
                after_current: false,
                ..
            } | PlayerCmd::PlayTrack { .. }
                | PlayerCmd::Stop
        )
    });
    let last_toggle_station: Option<String> = last_tune_idx.and_then(|lt| match &batch[lt] {
        PlayerCmd::Select {
            station,
            toggle: true,
            after_current: false,
        } => Some(station.clone()),
        _ => None,
    });

    let mut filtered: Vec<PlayerCmd> = Vec::with_capacity(batch.len());
    for (idx, cmd) in batch.into_iter().enumerate() {
        if let Some(last_d) = last_duck_idx {
            if idx < last_d && matches!(cmd, PlayerCmd::SetDuck { .. }) {
                continue;
            }
        }
        if let Some(last_c) = last_ctx_idx {
            if idx < last_c && matches!(cmd, PlayerCmd::SetContext { .. }) {
                continue;
            }
        }
        if let Some(last_u) = last_ui_idx {
            if matches!(cmd, PlayerCmd::SetUiState { .. }) {
                if idx == last_u {
                    filtered.push(PlayerCmd::SetUiState {
                        wheel_slots: merged_wheel_slots.take(),
                        modal_open: merged_modal_open.take(),
                        modal_target: merged_modal_target.take(),
                        modal_idx: merged_modal_idx.take(),
                        mission_sound: merged_mission_sound.take(),
                        car_voices: merged_car_voices.take(),
                        wheel_mode: merged_wheel_mode.take(),
                        f3_section: merged_f3_section.take(),
                        extras_idx: merged_extras_idx.take(),
                        wx_boost: merged_wx_boost.take(),
                        storm_sky: merged_storm_sky.take(),
                        no_heat_haze: merged_no_heat_haze.take(),
                        menu_music: merged_menu_music.take(),
                        varied_login: merged_varied_login.take(),
                        immersion_mode: merged_immersion_mode.take(),
                        smart_trunk_mode: merged_smart_trunk_mode.take(),
                    });
                }
                continue;
            }
        }
        if let Some(lt) = last_tune_idx {
            if idx < lt {
                match &cmd {
                    PlayerCmd::Next
                    | PlayerCmd::Prev
                    | PlayerCmd::StepDelta { .. }
                    | PlayerCmd::PlayTrack { .. }
                    | PlayerCmd::Select {
                        toggle: false,
                        after_current: false,
                        ..
                    } => continue,
                    PlayerCmd::Select {
                        station,
                        toggle: true,
                        after_current: false,
                    } => {
                        if last_toggle_station.as_deref() != Some(station.as_str()) {
                            continue;
                        }
                    }
                    _ => {}
                }
            }
        }
        filtered.push(cmd);
    }

    // Re-filter any `Select(station, toggle: true)` before `last_tune_idx` if a differing tune existed between idx and lt
    if let Some(ref target_s) = last_toggle_station {
        if let Some(lt_new) = filtered.iter().rposition(|c| {
            matches!(
                c,
                PlayerCmd::Select {
                    after_current: false,
                    ..
                } | PlayerCmd::PlayTrack { .. }
                    | PlayerCmd::Stop
            )
        }) {
            let mut keep = vec![true; filtered.len()];
            let mut chain_ok = true;
            for i in (0..lt_new).rev() {
                match &filtered[i] {
                    PlayerCmd::Select {
                        station,
                        toggle: true,
                        after_current: false,
                    } => {
                        if !chain_ok || station != target_s {
                            keep[i] = false;
                            chain_ok = false;
                        }
                    }
                    PlayerCmd::Select {
                        after_current: false,
                        ..
                    }
                    | PlayerCmd::PlayTrack { .. }
                    | PlayerCmd::Stop => {
                        chain_ok = false;
                    }
                    _ => {}
                }
            }
            let mut idx_k = 0usize;
            filtered.retain(|_| {
                let k = keep[idx_k];
                idx_k += 1;
                k
            });
        }
    }

    // Collapse adjacent track step commands (`Next`, `Prev`, `StepDelta`)
    let mut out: Vec<PlayerCmd> = Vec::with_capacity(filtered.len());
    let mut pending_step: Option<isize> = None;
    let flush_step = |step_opt: &mut Option<isize>, dest: &mut Vec<PlayerCmd>| {
        if let Some(d) = step_opt.take() {
            if d == 1 {
                dest.push(PlayerCmd::Next);
            } else if d == -1 {
                dest.push(PlayerCmd::Prev);
            } else if d != 0 {
                dest.push(PlayerCmd::StepDelta { delta: d });
            }
        }
    };
    for cmd in filtered {
        match cmd {
            PlayerCmd::Next => {
                pending_step = Some(pending_step.unwrap_or(0) + 1);
            }
            PlayerCmd::Prev => {
                pending_step = Some(pending_step.unwrap_or(0) - 1);
            }
            PlayerCmd::StepDelta { delta } => {
                pending_step = Some(pending_step.unwrap_or(0) + delta);
            }
            other => {
                flush_step(&mut pending_step, &mut out);
                out.push(other);
            }
        }
    }
    flush_step(&mut pending_step, &mut out);
    out
}

fn audio_thread_main(
    scripts_dir: PathBuf,
    stations_dir: PathBuf,
    poll_storage: bool,
    cmd_rx: Receiver<PlayerCmd>,
) {
    let mut engine = EngineState::new(scripts_dir.clone(), stations_dir);
    let mut storage_poller = if poll_storage {
        Some(StorageCmdPoller::new(&scripts_dir))
    } else {
        None
    };

    engine.sync_ui_surfaces();
    let initial = engine.snapshot();
    publish_state(&initial);

    let mut last_tick_emit = Instant::now();
    let mut last_autosave = Instant::now();
    let mut last_obs_seq: u64 = 0;
    let mut last_we_key: (u64, u32, i32) = (0, 0, 0);
    let mut last_mission_active = native_meta::is_mission_active();

    loop {
        let mut dirty = false;

        let mut batch: Vec<PlayerCmd> = Vec::new();
        match cmd_rx.recv_timeout(Duration::from_millis(35)) {
            Ok(cmd) => {
                batch.push(cmd);
                while let Ok(next) = cmd_rx.try_recv() {
                    batch.push(next);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                engine.stop_playback(false);
                engine.flush_persisted_state(true);
                break;
            }
        }
        if !batch.is_empty() {
            for cmd in coalesce_cmd_batch(batch) {
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    engine.apply_cmd(cmd)
                }));
                match res {
                    Ok(true) => dirty = true,
                    Ok(false) => {
                        engine.stop_playback(false);
                engine.flush_persisted_state(true);
                        return;
                    }
                    Err(_) => {
                        engine.last_error = Some("Erro interno recuperado no motor de áudio".into());
                        dirty = true;
                    }
                }
            }
        }

        // Poll `scripts/.data/vicewaves.json` on ABI 1.1 hosts (disabled on ABI 1.3+ where host events deliver directly)
        if let Some(poller) = &mut storage_poller {
            if let Some(cmd) = poller.poll() {
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    engine.apply_cmd(cmd)
                }));
                match res {
                    Ok(true) => dirty = true,
                    Ok(false) => {
                        engine.stop_playback(false);
                engine.flush_persisted_state(true);
                        break;
                    }
                    Err(_) => {
                        engine.last_error = Some("Erro interno recuperado no motor de áudio".into());
                        dirty = true;
                    }
                }
            }
        }

        // OS-level pause watchdog: GTA VI suspends the script VM on Pause Menu / Map (Start/Esc).
        engine.sync_vm_suspend(crate::is_game_vm_suspended());

        // Auto-advance when current track/vinheta completes, or handle dynamic DJ crossfades / stall recovery
        let mut recovered = false;
        if let Some(sidx) = engine.active_station_idx {
            let is_live = engine
                .stations
                .get(sidx)
                .map(|s| s.is_live)
                .unwrap_or(false);
            if is_live && engine.poll_live_meta() {
                dirty = true;
            }
            // Mesma rede de seguranca das estacoes locais: a saida de som do Windows caiu/trocou.
            if is_live && !engine.is_effectively_paused() {
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    engine.recover_stalled_audio_if_needed()
                })) {
                    Ok(false) => {}
                    Ok(true) => {
                        recovered = true;
                        dirty = true;
                    }
                    Err(_) => {
                        engine.last_error = Some("Erro recuperado na radio ao vivo".into());
                        dirty = true;
                    }
                }
            }
            let has_tracks = engine
                .stations
                .get(sidx)
                .map(|s| !s.tracks.is_empty())
                .unwrap_or(false);
            if !is_live && has_tracks && !engine.is_effectively_paused() {
                let tick_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let mut d = false;
                    let mut r = false;
                    if engine.outgoing_sink.as_ref().map(|s| s.empty()).unwrap_or(false) {
                        engine.outgoing_sink = None;
                    }
                    if engine.update_dynamic_vinheta() {
                        d = true;
                    }
                    let club_exit = engine.read_club_exit();
                    if should_start_club_crossfade(
                        engine.auto_dj_rules(),
                        engine.is_vinheta,
                        engine.sink.is_some(),
                        engine.outgoing_sink.is_some(),
                        engine.current_duration,
                        engine.current_elapsed(),
                        engine.spatial.load_local_pos(),
                        club_exit,
                    ) {
                        engine.start_club_crossfade();
                        d = true;
                    }
                    let sink_finished = engine.sink.as_ref().map(|s| s.empty()).unwrap_or(false);
                    if sink_finished && !engine.waiting_next_track_for_vinheta {
                        if engine.vinheta_sink.is_some() {
                            let v_rem =
                                (engine.vinheta_duration - engine.vinheta_spatial.load_pos()).max(0.0);
                            let intro_lead = if engine.vinheta_is_podcast_intro {
                                compute_podcast_intro_lead(engine.vinheta_duration)
                            } else {
                                compute_vinheta_timings(engine.current_duration, engine.vinheta_duration)
                                    .1
                            };
                            if v_rem <= intro_lead {
                                engine.step_track(true, false);
                            } else {
                                engine.sink = None;
                                engine.is_vinheta = true;
                                engine.waiting_next_track_for_vinheta = true;
                            }
                        } else {
                            engine.step_track(true, true);
                        }
                        d = true;
                    } else if engine.recover_stalled_audio_if_needed() {
                        r = true;
                        d = true;
                    }
                    (d, r)
                }));
                match tick_res {
                    Ok((d, r)) => {
                        if d {
                            dirty = true;
                        }
                        if r {
                            recovered = true;
                        }
                    }
                    Err(_) => {
                        engine.last_error = Some("Erro recuperado na reprodução".into());
                        dirty = true;
                    }
                }
            }
        }

        let cur_obs_seq = native_meta::latest_observed_receiver().seq;
        if cur_obs_seq != last_obs_seq {
            last_obs_seq = cur_obs_seq;
            dirty = true;
        }
        let cur_we = native_meta::latest_world_emitter();
        let cur_we_key = (
            cur_we.emitter_id,
            cur_we.station_hash,
            (cur_we.eff_vol * 30.0) as i32,
        );
        if cur_we_key != last_we_key {
            last_we_key = cur_we_key;
            dirty = true;
        }
        let cur_mission = native_meta::is_mission_active();
        if cur_mission != last_mission_active {
            last_mission_active = cur_mission;
            engine.on_mission_change(cur_mission);
            dirty = true;
        }

        if !engine.vm_suspended_paused {
            engine.advance_listen_clock();
            engine.tick_voice_entry();
            engine.tick_neighbor();
        } else {
            engine.last_listen_tick = Instant::now();
        }
        // Flush debounced progress changes (every >= 2s when dirty)
        engine.flush_persisted_state(false);

        // Periodic progress push while playing (every 400ms) + autosave every 10s
        let is_active = engine.active_station_idx.is_some()
            && !engine.is_effectively_paused();
        if !is_active && !recovered {
            engine.last_heartbeat = engine
                .spatial
                .load_heartbeat()
                .wrapping_add(engine.vinheta_spatial.load_heartbeat());
            engine.last_heartbeat_at = Instant::now();
        }
        if dirty || (is_active && last_tick_emit.elapsed() >= Duration::from_millis(400)) {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                engine.sync_ui_surfaces();
                let snap = engine.snapshot();
                publish_state(&snap);
            }));
            last_tick_emit = Instant::now();
        }
        if is_active && last_autosave.elapsed() >= Duration::from_secs(10) {
            engine.save_current_progress();
            last_autosave = Instant::now();
        }
    }
}

/// Quanto a musica demora a subir quando o jogador pediu a troca (era 1,1 s, soava como atraso).
const QUICK_FADE_IN_SECS: f64 = 0.12;
const MP3_RESYNC_SCAN_BYTES: usize = 512 * 1024;
/// Quantas faixas seguintes tentar quando a escolhida nao abre (evita laco com pasta toda quebrada).
const MAX_UNPLAYABLE_SKIPS: usize = 6;

fn read_head(path: &std::path::Path, max: usize) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut buf = Vec::with_capacity(max.min(64 * 1024));
    File::open(path)?.take(max as u64).read_to_end(&mut buf)?;
    Ok(buf)
}

/// Tamanho em bytes de um quadro MP3 (Layer III) a partir do cabecalho de 4 bytes; `None` se invalido.
fn mp3_frame_len(h: &[u8]) -> Option<usize> {
    if h.len() < 4 || h[0] != 0xFF || (h[1] & 0xE0) != 0xE0 {
        return None;
    }
    let version = (h[1] >> 3) & 0x3; // 3 = MPEG1, 2 = MPEG2, 0 = MPEG2.5, 1 = reservado
    let layer = (h[1] >> 1) & 0x3; // 1 = Layer III
    if version == 1 || layer != 1 {
        return None;
    }
    let br_idx = (h[2] >> 4) as usize;
    let sr_idx = ((h[2] >> 2) & 0x3) as usize;
    if br_idx == 0 || br_idx == 15 || sr_idx == 3 {
        return None;
    }
    const BR_V1: [usize; 16] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0];
    const BR_V2: [usize; 16] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0];
    let sr = match version {
        3 => [44_100usize, 48_000, 32_000][sr_idx],
        2 => [22_050usize, 24_000, 16_000][sr_idx],
        _ => [11_025usize, 12_000, 8_000][sr_idx],
    };
    let pad = ((h[2] >> 1) & 1) as usize;
    let len = if version == 3 {
        144 * BR_V1[br_idx] * 1000 / sr + pad
    } else {
        72 * BR_V2[br_idx] * 1000 / sr + pad
    };
    if len < 24 {
        None
    } else {
        Some(len)
    }
}

/// Quadros do inicio do MP3 (indices) a partir dos quais se tenta reabrir um arquivo que o
/// decodificador recusa: os primeiros quadros de alguns rips dependem de dados que nao existem.
const MP3_RESYNC_FRAMES: [usize; 12] = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64];

/// Posicoes (em bytes) dos quadros de indice `wanted` (0 = primeiro quadro, depois do ID3v2), na ordem
/// dada. So anda por quadros confirmados por outro quadro logo em seguida, para nao confundir lixo com
/// sincronia; para quando a sincronia acaba.
fn mp3_frame_offsets(buf: &[u8], wanted: &[usize]) -> Vec<u64> {
    let mut p = 0usize;
    if buf.len() >= 10 && &buf[0..3] == b"ID3" {
        let sz = ((buf[6] & 0x7F) as usize) << 21
            | ((buf[7] & 0x7F) as usize) << 14
            | ((buf[8] & 0x7F) as usize) << 7
            | (buf[9] & 0x7F) as usize;
        p = 10 + sz;
    }
    let confirmed = |p: usize| -> Option<usize> {
        let l = mp3_frame_len(buf.get(p..p + 4)?)?;
        mp3_frame_len(buf.get(p + l..p + l + 4)?)?;
        Some(l)
    };
    while p + 8 <= buf.len() && confirmed(p).is_none() {
        p += 1;
    }
    let last = wanted.iter().copied().max().unwrap_or(0);
    let mut out = Vec::new();
    let mut idx = 0usize;
    while idx <= last {
        let Some(len) = confirmed(p) else { break };
        if wanted.contains(&idx) {
            out.push(p as u64);
        }
        p += len;
        idx += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_do_carrossel_igual_nas_nossas_e_nas_originais() {
        assert_eq!(crate::native_meta::wheel_volume_db(1.0), 0.0);
        assert_eq!(crate::native_meta::wheel_volume_db(0.0), -100.0);
        for v in [0.05f32, 0.25, 0.5, 0.75, 0.95] {
            let nossa = 20.0 * v.powf(1.15).log10();
            assert!((crate::native_meta::wheel_volume_db(v) - nossa).abs() < 0.01, "{v}");
        }
        let cmd: PlayerCmd = serde_json::from_str(r#"{"action":"wheel_volume","value":0.4}"#).unwrap();
        assert!(matches!(cmd, PlayerCmd::WheelVolume { value } if (value - 0.4).abs() < 1e-6));
        let cmd: PlayerCmd = serde_json::from_str(r#"{"action":"pad_kind","value":2}"#).unwrap();
        assert!(matches!(cmd, PlayerCmd::PadKind { value: 2 }));
    }

    /// MP3 sintetico: `id3_payload` bytes de ID3v2 seguidos de `frames` quadros de 417 bytes.
    fn fake_mp3(id3_payload: usize, frames: usize) -> Vec<u8> {
        let mut v = Vec::new();
        if id3_payload > 0 {
            v.extend_from_slice(b"ID3\x03\x00\x00");
            v.extend_from_slice(&[0, 0, (id3_payload >> 7) as u8 & 0x7F, id3_payload as u8 & 0x7F]);
            v.extend(std::iter::repeat(0u8).take(id3_payload));
        }
        for _ in 0..frames {
            v.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]); // MPEG1 L3 128 kbps 44.1 kHz = 417 bytes
            v.extend(std::iter::repeat(0u8).take(417 - 4));
        }
        v
    }

    #[test]
    fn mp3_frame_length_matches_known_headers() {
        assert_eq!(mp3_frame_len(&[0xFF, 0xFB, 0x90, 0x00]), Some(417));
        assert_eq!(mp3_frame_len(&[0xFF, 0xFB, 0x92, 0x00]), Some(418), "com padding");
        assert_eq!(mp3_frame_len(&[0xFF, 0xFB, 0xE0, 0x00]), Some(1044), "320 kbps");
        assert_eq!(mp3_frame_len(&[0x00, 0xFB, 0x90, 0x00]), None);
        assert_eq!(mp3_frame_len(&[0xFF, 0xFB, 0xF0, 0x00]), None, "bitrate invalido");
        assert_eq!(mp3_frame_len(&[0xFF, 0xFD, 0x90, 0x00]), None, "Layer II nao e MP3");
    }

    #[test]
    fn mp3_frame_offsets_land_on_frame_boundaries() {
        let plain = fake_mp3(0, 8);
        assert_eq!(mp3_frame_offsets(&plain, &[1, 3]), vec![417, 3 * 417]);
        // com ID3v2 na frente
        let tagged = fake_mp3(300, 8);
        assert_eq!(mp3_frame_offsets(&tagged, &[0, 2]), vec![310, 310 + 2 * 417]);
        // lixo antes dos quadros: acha a sincronia mesmo assim
        let mut junk = vec![0x12u8; 37];
        junk.extend(fake_mp3(0, 8));
        assert_eq!(mp3_frame_offsets(&junk, &[1]), vec![37 + 417]);
        // pede alem do que existe: devolve so o que ha (o ultimo quadro nao e confirmado por um seguinte)
        assert_eq!(mp3_frame_offsets(&fake_mp3(0, 4), &[1, 2, 50]), vec![417, 2 * 417]);
    }

    #[test]
    fn mp3_frame_offsets_refuse_short_or_garbage_input() {
        assert!(mp3_frame_offsets(&[], &[1]).is_empty());
        assert!(mp3_frame_offsets(&[0u8; 5000], &[1]).is_empty());
        assert!(mp3_frame_offsets(&fake_mp3(0, 1), &[1]).is_empty(), "um quadro so nao tem o seguinte");
    }

    /// Diagnostico: para um arquivo (VW_FILE) tenta abrir a partir de cada quadro e mostra o resultado.
    #[test]
    #[ignore]
    fn probe_mp3_offsets() {
        let file = std::env::var("VW_FILE").expect("defina VW_FILE");
        let path = std::path::Path::new(&file);
        let head = read_head(path, MP3_RESYNC_SCAN_BYTES).unwrap();
        let mut p = 0usize;
        if head.len() >= 10 && &head[0..3] == b"ID3" {
            p = 10 + (((head[6] & 0x7F) as usize) << 21
                | ((head[7] & 0x7F) as usize) << 14
                | ((head[8] & 0x7F) as usize) << 7
                | (head[9] & 0x7F) as usize);
        }
        println!("offset 0           -> {:?}", crate::decode::open(path, 0).map(|_| "ok"));
        let mut idx = 0usize;
        while let Some(l) = head.get(p..p + 4).and_then(mp3_frame_len) {
            if idx < 6 || idx % 40 == 0 {
                let r = crate::decode::open(path, p as u64);
                println!("quadro {idx:>4} @ {p:>7} -> {:?}", r.map(|_| "ok"));
            }
            p += l;
            idx += 1;
            if idx > 400 {
                break;
            }
        }
    }

    /// Ferramenta de diagnostico (nao roda no `cargo test` normal): abre com o MESMO decodificador do
    /// plugin cada musica/vinheta de uma biblioteca e confere que decodifica e que o seek funciona.
    /// Uso: `$env:VW_LIB="C:\...\scripts\vicewaves_stations"; cargo test --release scan_library -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn scan_library_decodes() {
        let dir = std::env::var("VW_LIB").expect("defina VW_LIB com a pasta vicewaves_stations");
        let stations = crate::stations::scan_stations(std::path::Path::new(&dir));
        let mut checked = 0usize;
        let mut failures: Vec<String> = Vec::new();
        for st in &stations {
            let mut st_fail = 0usize;
            let clips = st.tracks.iter().chain(st.vinhetas.iter().map(|v| &v.track));
            for t in clips {
                checked += 1;
                let mut problem: Option<String> = None;
                match EngineState::open_decoder_safe(&t.path) {
                    Err(e) => problem = Some(e),
                    Ok(dec) => {
                        let n = dec.take(44_100 * 2).count();
                        if n == 0 {
                            problem = Some("decodificou 0 amostras".into());
                        } else if let Ok(mut d2) = EngineState::open_decoder_safe(&t.path) {
                            // o radio entra no meio da faixa: seek que falha cai no inicio (ok), mas panico/erro nao
                            if !d2.jump(60.0) && t.duration_secs > 70.0 {
                                problem = Some("nao conseguiu pular para 1:00".into());
                            }
                        }
                    }
                }
                if let Some(p) = problem {
                    st_fail += 1;
                    failures.push(format!("[{}] {} -> {p}", st.id, t.path.display()));
                }
            }
            println!("{:<24} {:>3} faixas, {:>2} vinhetas, {} falhas", st.id, st.tracks.len(), st.vinhetas.len(), st_fail);
        }
        println!("verificados: {checked}  falhas: {}", failures.len());
        for f in &failures {
            println!("FALHA {f}");
        }
        assert!(failures.is_empty(), "{} arquivo(s) nao tocam", failures.len());
    }

    /// Diagnostico (`VW_LIB=<pasta das estacoes> cargo test --release order_quality -- --ignored --nocapture`):
    /// roda o embaralhamento em cada estacao real e mede a separacao entre repeticoes do mesmo artista.
    #[test]
    #[ignore]
    fn order_quality_on_real_library() {
        let root = std::env::var("VW_LIB").expect("defina VW_LIB");
        let stations = crate::stations::scan_stations(std::path::Path::new(&root));
        for st in &stations {
            let tracks = &st.tracks;
            if tracks.len() < 2 {
                continue;
            }
            let mut worst_gap = usize::MAX;
            let mut back_to_back = 0usize;
            let mut worst_open = 0usize;
            let mut cyc_gap_sum = 0usize;
            let mut cyc_gap_cnt = 0usize;
            for seed in 1u64..=200 {
                let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                let order = build_smart_radio_order(tracks, &mut rng, &[], &[]);
                assert_eq!(order.len(), tracks.len());
                let mut last: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
                let mut open: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
                for (pos, &tid) in order.iter().enumerate() {
                    let key = primary_artist_key(&tracks[tid].artist, tid);
                    if pos < 20 {
                        *open.entry(key.clone()).or_insert(0) += 1;
                    }
                    if let Some(prev) = last.insert(key, pos) {
                        let gap = pos - prev;
                        worst_gap = worst_gap.min(gap);
                        cyc_gap_sum += gap;
                        cyc_gap_cnt += 1;
                        if gap == 1 {
                            back_to_back += 1;
                        }
                    }
                }
                worst_open = worst_open.max(open.values().copied().max().unwrap_or(0));
            }
            let artists: std::collections::HashSet<String> = tracks
                .iter()
                .enumerate()
                .map(|(i, t)| primary_artist_key(&t.artist, i))
                .collect();
            println!(
                "{:<24} {:>3} faixas {:>3} artistas | menor distancia {:>2} | colados {} | distancia media {:.1} | max do mesmo artista nas 20 primeiras {}",
                st.id,
                tracks.len(),
                artists.len(),
                worst_gap,
                back_to_back,
                cyc_gap_sum as f64 / cyc_gap_cnt.max(1) as f64,
                worst_open
            );
        }
    }

    fn mk_track(artist: &str, title: &str) -> TrackInfo {
        TrackInfo {
            path: PathBuf::from(format!("{artist} - {title}.mp3")),
            title: title.to_string(),
            artist: artist.to_string(),
            duration_secs: 200.0,
            is_hit: false,
        }
    }

    fn mk_hit_track(artist: &str, title: &str) -> TrackInfo {
        TrackInfo {
            path: PathBuf::from(format!("hits/{artist} - {title}.mp3")),
            title: title.to_string(),
            artist: artist.to_string(),
            duration_secs: 200.0,
            is_hit: true,
        }
    }

    fn build_cdr_fixture() -> Vec<TrackInfo> {
        let mut tracks = Vec::new();
        for i in 0..8 {
            tracks.push(mk_track("Linkin Park", &format!("LP {i}")));
        }
        tracks.push(mk_track("Linkin Park & Jay-Z", "Numb Encore"));
        for i in 0..5 {
            tracks.push(mk_track("Paramore", &format!("Paramore {i}")));
            tracks.push(mk_track("3 Doors Down", &format!("3DD {i}")));
        }
        for i in 0..36 {
            tracks.push(mk_track(&format!("Artist {i}"), &format!("Song {i}")));
        }
        tracks
    }

    #[test]
    fn smart_order_is_exact_permutation_and_separates_artists() {
        let tracks = build_cdr_fixture();
        for seed in 1u64..=25 {
            let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let order = build_smart_radio_order(&tracks, &mut rng, &[], &[]);
            assert_eq!(order.len(), tracks.len());
            let mut sorted = order.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, (0..tracks.len()).collect::<Vec<_>>());

            let mut last_pos: std::collections::HashMap<String, usize> =
                std::collections::HashMap::new();
            let mut min_gap = usize::MAX;
            for (pos, &tid) in order.iter().enumerate() {
                let key = primary_artist_key(&tracks[tid].artist, tid);
                if let Some(prev) = last_pos.insert(key, pos) {
                    let gap = pos - prev;
                    if gap < min_gap {
                        min_gap = gap;
                    }
                }
            }
            assert!(
                min_gap >= 3,
                "seed={seed}: same-artist distance dropped to {min_gap}"
            );
        }
    }

    #[test]
    fn smart_order_avoids_wrap_repeats() {
        let tracks = build_cdr_fixture();
        let mut rng = 42u64;
        let first = build_smart_radio_order(&tracks, &mut rng, &[], &[]);
        let (tail_artists, tail_tracks) = extract_tail_history(&tracks, &first);
        let second = build_smart_radio_order(&tracks, &mut rng, &tail_artists, &tail_tracks);
        assert_eq!(second.len(), tracks.len());

        for &tid in &second[..4] {
            assert!(!tail_tracks.contains(&tid));
            let key = primary_artist_key(&tracks[tid].artist, tid);
            assert!(!tail_artists.contains(&key));
        }
    }

    #[test]
    fn smart_order_edge_cases() {
        let mut rng = 7u64;
        assert!(build_smart_radio_order(&[], &mut rng, &[], &[]).is_empty());

        let one = vec![mk_track("A", "1")];
        assert_eq!(build_smart_radio_order(&one, &mut rng, &[], &[]), vec![0]);

        let two = vec![mk_track("A", "1"), mk_track("B", "2")];
        let mut o2 = build_smart_radio_order(&two, &mut rng, &[], &[]);
        o2.sort_unstable();
        assert_eq!(o2, vec![0, 1]);

        let single_artist: Vec<TrackInfo> =
            (0..5).map(|i| mk_track("Linkin Park", &format!("S{i}"))).collect();
        let mut os = build_smart_radio_order(&single_artist, &mut rng, &[], &[]);
        os.sort_unstable();
        assert_eq!(os, vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn spatial_control_heartbeat_increments() {
        let ctrl = SpatialControl::new();
        assert_eq!(ctrl.load_heartbeat(), 0);
        ctrl.bump_heartbeat();
        ctrl.bump_heartbeat();
        assert_eq!(ctrl.load_heartbeat(), 2);
    }

    #[test]
    fn smart_order_prioritizes_hits_front_row() {
        let mut tracks = Vec::new();
        for i in 0..8 {
            tracks.push(mk_hit_track(&format!("HitArtist {i}"), &format!("Hit {i}")));
        }
        for i in 0..8 {
            tracks.push(mk_track(&format!("DeepArtist {i}"), &format!("Deep {i}")));
        }
        let mut rng = 12345u64;
        let order = build_smart_radio_order(&tracks, &mut rng, &[], &[]);
        assert_eq!(order.len(), tracks.len());
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..tracks.len()).collect::<Vec<_>>());

        // First two slots are always from `hits/` ("Primeira Fileira"), followed by 1 deep cut (2:1)
        assert!(tracks[order[0]].is_hit);
        assert!(tracks[order[1]].is_hit);
        assert!(!tracks[order[2]].is_hit);
        assert!(tracks[order[3]].is_hit);
        assert!(tracks[order[4]].is_hit);
        assert!(!tracks[order[5]].is_hit);
    }

    #[test]
    fn smart_order_gives_high_artist_variety_in_opening_window() {
        let tracks = build_cdr_fixture();
        for seed in 1u64..=25 {
            let mut rng = seed.wrapping_mul(0x517C_C1B7_2722_0A95);
            let order = build_smart_radio_order(&tracks, &mut rng, &[], &[]);
            let mut seen: std::collections::HashMap<String, usize> =
                std::collections::HashMap::new();
            for &tid in &order[..15] {
                let key = primary_artist_key(&tracks[tid].artist, tid);
                *seen.entry(key).or_insert(0) += 1;
            }
            let max_per_artist = seen.values().copied().max().unwrap_or(0);
            assert!(
                seen.len() >= 11,
                "seed={seed}: expected >= 11 unique artists in first 15 tracks, got {}",
                seen.len()
            );
            assert!(
                max_per_artist <= 3,
                "seed={seed}: expected <= 3 tracks from same artist in first 15 tracks, got {max_per_artist}"
            );
        }
    }

    #[test]
    fn smart_order_avoids_cross_pool_hit_and_other_artist_collisions() {
        let mut tracks = Vec::new();
        for i in 0..3 {
            tracks.push(mk_hit_track("Linkin Park", &format!("LP Hit {i}")));
            tracks.push(mk_track("Linkin Park", &format!("LP Deep {i}")));
        }
        for i in 0..10 {
            tracks.push(mk_hit_track(&format!("HitOther {i}"), &format!("HO {i}")));
            tracks.push(mk_track(&format!("DeepOther {i}"), &format!("DO {i}")));
        }
        for seed in 1u64..=25 {
            let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let order = build_smart_radio_order(&tracks, &mut rng, &[], &[]);
            assert_eq!(order.len(), tracks.len());
            let mut sorted = order.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, (0..tracks.len()).collect::<Vec<_>>());
            assert!(tracks[order[0]].is_hit);
            assert!(tracks[order[1]].is_hit);
            assert!(!tracks[order[2]].is_hit);

            for w in order.windows(2) {
                let k0 = primary_artist_key(&tracks[w[0]].artist, w[0]);
                let k1 = primary_artist_key(&tracks[w[1]].artist, w[1]);
                if k0 == "linkin park" && k1 == "linkin park" {
                    panic!("seed={seed}: back-to-back linkin park play across hits/other pools");
                }
            }
        }
    }

    #[test]
    fn club_reverb_produces_finite_decay() {
        let mut rev = ClubReverb::new(44_100);
        let (wl, wr) = rev.process(0.8, -0.8);
        assert!(wl.is_finite() && wr.is_finite());
        for _ in 0..3000 {
            let (dl, dr) = rev.process(0.0, 0.0);
            assert!(dl.is_finite() && dr.is_finite());
        }
    }

    /// The pre-0.4.2 2-comb club reverb, kept only as a reference for level matching.
    struct LegacyClubReverb {
        c: [ClubComb; 4],
    }

    impl LegacyClubReverb {
        fn new() -> Self {
            Self {
                c: [ClubComb::new(1553), ClubComb::new(2179), ClubComb::new(1693), ClubComb::new(2341)],
            }
        }
        fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
            let mono = 0.5 * (l + r);
            let wl = self.c[0].tick(l * 0.65 + mono * 0.35, 0.54, 0.42) + self.c[1].tick(mono, 0.52, 0.46);
            let wr = self.c[2].tick(r * 0.65 + mono * 0.35, 0.54, 0.42) + self.c[3].tick(mono, 0.52, 0.46);
            (wl * 0.36, wr * 0.36)
        }
    }

    /// Deterministic white noise in [-0.5, 0.5].
    fn noise(seed: &mut u32) -> f32 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        (*seed as f32 / u32::MAX as f32) - 0.5
    }

    #[test]
    fn club_reverb_keeps_level_but_is_dense_not_fluttery() {
        let sr = 44_100;
        // 1) Same wet level as the legacy reverb on program-like noise (±1.5 dB).
        let (mut new, mut old) = (ClubReverb::new(sr), LegacyClubReverb::new());
        let (mut e_new, mut e_old, mut seed) = (0.0f64, 0.0f64, 7u32);
        for i in 0..(sr as usize * 4) {
            let x = noise(&mut seed);
            let (a, b) = new.process(x, x);
            let (c, d) = old.process(x, x);
            if i > sr as usize {
                e_new += (a * a + b * b) as f64;
                e_old += (c * c + d * d) as f64;
            }
        }
        let diff_db = 10.0 * (e_new / e_old).log10();
        assert!(diff_db.abs() < 1.5, "wet level changed by {diff_db:.2} dB");

        // 2) Echo density: distinct reflections in the first 100 ms of the impulse response.
        let count_taps = |ir: &[f32]| {
            let peak = ir.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            ir.iter().filter(|v| v.abs() > peak * 0.01).count()
        };
        let n100 = sr as usize / 10;
        let mut new = ClubReverb::new(sr);
        let mut old = LegacyClubReverb::new();
        let ir_new: Vec<f32> = (0..n100).map(|i| new.process(if i == 0 { 1.0 } else { 0.0 }, 0.0).0).collect();
        let ir_old: Vec<f32> = (0..n100).map(|i| old.process(if i == 0 { 1.0 } else { 0.0 }, 0.0).0).collect();
        let (t_new, t_old) = (count_taps(&ir_new), count_taps(&ir_old));
        assert!(t_new > 20 * t_old.max(1), "echo density new={t_new} old={t_old}");

        // 3) Tail decays (stable): energy in 2nd second << 1st second after a burst.
        let mut rev = ClubReverb::new(sr);
        for _ in 0..4410 {
            rev.process(noise(&mut seed), noise(&mut seed));
        }
        let mut e1 = 0.0f64;
        let mut e2 = 0.0f64;
        for i in 0..(sr as usize * 2) {
            let (a, b) = rev.process(0.0, 0.0);
            assert!(a.is_finite() && b.is_finite());
            if i < sr as usize { e1 += (a * a) as f64 } else { e2 += (a * a) as f64 }
        }
        assert!(e2 < e1 * 0.01, "tail must decay ≥20 dB in 1 s (RT60 ≈ 0.7 s)");
    }

    #[test]
    fn club_sub_keeps_thump_but_cuts_low_mid_mud() {
        let sr = 48_000u32;
        // Old: one-pole @115 Hz, mix 0.50. New: two one-poles @CLUB_SUB_HZ, mix CLUB_SUB_MIX.
        let gain = |f: f32, two_pole: bool| {
            let (fc, mix) = if two_pole { (CLUB_SUB_HZ, CLUB_SUB_MIX) } else { (115.0, 0.50) };
            let a = if two_pole {
                one_pole_alpha(fc, sr)
            } else {
                (core::f32::consts::TAU * 115.0 / sr as f32).clamp(0.005, 0.06)
            };
            let (mut s1, mut s2, mut e) = (0.0f32, 0.0f32, 0.0f64);
            let n = sr as usize;
            for i in 0..n {
                let x = (core::f32::consts::TAU * f * i as f32 / sr as f32).sin();
                s1 += a * (x - s1);
                s2 += a * (s1 - s2);
                let y = if two_pole { s2 } else { s1 } * mix;
                if i > n / 2 {
                    e += (y * y) as f64;
                }
            }
            (e / (n / 2) as f64 * 2.0).sqrt() as f32
        };
        let db = |x: f32| 20.0 * x.log10();
        // Chest thump at 50 Hz within 1 dB of the old sound.
        assert!((db(gain(50.0, true)) - db(gain(50.0, false))).abs() < 1.0);
        // At least 6 dB less leakage at 300 Hz (low-mid "mud").
        assert!(db(gain(300.0, true)) < db(gain(300.0, false)) - 6.0);
    }

    #[test]
    fn smooth_gain_envelope_attacks_faster_than_release() {
        let sr = 44_100;
        let down = smooth_gain_step(1.0, 0.3, sr);
        let up = smooth_gain_step(0.3, 1.0, sr);
        let down_delta = (1.0 - down).abs();
        let up_delta = (up - 0.3).abs();
        assert!(down_delta > up_delta * 3.0);
        assert!(down.is_finite() && up.is_finite());
        assert!((0.0..=1.25).contains(&down));
        assert!((0.0..=1.25).contains(&up));
    }

    #[test]
    fn find_track_query_matches_accents_and_artist() {
        let tracks = vec![
            mk_track("Wesley Safadão", "Camarote"),
            mk_track("MC Tekinho SP", "Lá no Camarote (Pesadão Remix)"),
            mk_track("Afrojack", "Rock The House"),
        ];
        assert_eq!(
            find_track_index_by_query(&tracks, &fold_query_text("La no Camarote")),
            Some(1)
        );
        assert_eq!(
            find_track_index_by_query(&tracks, &fold_query_text("wesley safadao - camarote")),
            Some(0)
        );
        assert_eq!(
            find_track_index_by_query(&tracks, &fold_query_text("inexistente")),
            None
        );
    }

    fn mk_station(id: &str, tracks: Vec<TrackInfo>) -> Station {
        Station {
            id: id.to_string(),
            name: id.to_string(),
            subtitle: String::new(),
            badge: String::new(),
            category: String::new(),
            club: false,
            wheel: None,
            mode: StationMode::Radio,
            accent: "#ff4d94".to_string(),
            shuffle: true,
            vinheta_every: 2,
            cover_path: None,
            cover_slot: None,
            is_live: false,
            stream_url: None,
            fallback_urls: Vec::new(),
            radio_browser_uuid: None,
            tracks,
            vinhetas: Vec::new(),
        }
    }

    #[test]
    fn resolve_track_query_candidates_uses_priority_fallback() {
        let stations_no_fein = vec![
            mk_station("06_Baile_da_Rua", vec![mk_track("Drake", "Hotline Bling")]),
            mk_station("09_Balada_VIP", vec![mk_track("The Weeknd", "The Hills (RL Grime Remix)")]),
        ];
        assert_eq!(
            resolve_track_query_candidates(&stations_no_fein, "06_Baile_da_Rua", "FE!N|FEIN|The Hills"),
            Some((1, 0))
        );

        let stations_with_fein = vec![
            mk_station(
                "06_Baile_da_Rua",
                vec![
                    mk_track("Drake", "Hotline Bling"),
                    mk_track("Travis Scott feat. Playboi Carti", "FE!N"),
                ],
            ),
            mk_station("09_Balada_VIP", vec![mk_track("The Weeknd", "The Hills (RL Grime Remix)")]),
        ];
        assert_eq!(
            resolve_track_query_candidates(&stations_with_fein, "06_Baile_da_Rua", "FE!N|FEIN|The Hills"),
            Some((0, 1))
        );
    }

    #[test]
    fn compute_vinheta_timings_scales_naturally() {
        assert_eq!(compute_vinheta_timings(5.0, 4.0), (0.0, 1.8));
        assert_eq!(compute_vinheta_timings(180.0, 4.0), (4.5, 1.8));
        assert_eq!(compute_vinheta_timings(12.0, 0.8), (3.0, 0.5));
        assert_eq!(compute_vinheta_timings(240.0, 10.0), (4.5, 2.4));
        assert_eq!(compute_vinheta_timings(180.0, 0.0), (4.5, 1.5));
    }

    fn mk_vinheta(name: &str, contexts: Vec<VinhetaContext>, target: Option<&str>) -> VinhetaClip {
        VinhetaClip {
            track: TrackInfo {
                path: PathBuf::from(format!("vinhetas/{name}.wav")),
                title: name.to_string(),
                artist: String::new(),
                duration_secs: 4.0,
                is_hit: false,
            },
            contexts,
            target_track_query: target.map(str::to_string),
        }
    }

    #[test]
    fn contextual_vinheta_prefers_highest_priority_active_context() {
        let clips = vec![
            mk_vinheta("geral", vec![VinhetaContext::General], None),
            mk_vinheta("carro", vec![VinhetaContext::Driving], None),
            mk_vinheta("noite", vec![VinhetaContext::Night], None),
            mk_vinheta("chuva", vec![VinhetaContext::Rain], None),
            mk_vinheta("veloz", vec![VinhetaContext::HighSpeed], None),
            mk_vinheta("policia", vec![VinhetaContext::Wanted], None),
        ];
        let mut rng = 123u64;
        let cd = HashMap::new();

        let wanted_ctx = GameContext {
            hour: 22,
            rain: 0.6,
            speed_kmh: 160.0,
            wanted: 2,
            in_vehicle: true,
            in_club: false,
            ..GameContext::default()
        };
        assert_eq!(
            select_radio_vinheta_idx(&clips, &wanted_ctx, &cd, &[], 300.0, false, &mut rng),
            Some(5)
        );

        let speed_ctx = GameContext {
            wanted: 0,
            ..wanted_ctx
        };
        assert_eq!(
            select_radio_vinheta_idx(&clips, &speed_ctx, &cd, &[], 300.0, false, &mut rng),
            Some(4)
        );

        let rain_ctx = GameContext {
            speed_kmh: 40.0,
            ..speed_ctx
        };
        assert_eq!(
            select_radio_vinheta_idx(&clips, &rain_ctx, &cd, &[], 300.0, false, &mut rng),
            Some(3)
        );

        let night_ctx = GameContext {
            rain: 0.0,
            ..rain_ctx
        };
        assert_eq!(
            select_radio_vinheta_idx(&clips, &night_ctx, &cd, &[], 300.0, false, &mut rng),
            Some(2)
        );
    }

    #[test]
    fn contextual_vinheta_compound_tags_require_all_active_and_get_combo_bonus() {
        let clips = vec![
            mk_vinheta("noite", vec![VinhetaContext::Night], None),
            mk_vinheta("chuva", vec![VinhetaContext::Rain], None),
            mk_vinheta("noite_chuva", vec![VinhetaContext::Night, VinhetaContext::Rain], None),
        ];
        let mut rng = 77u64;
        let cd = HashMap::new();

        let dry_night = GameContext {
            hour: 23,
            rain: 0.0,
            ..GameContext::default()
        };
        assert_eq!(
            select_radio_vinheta_idx(&clips, &dry_night, &cd, &[], 500.0, false, &mut rng),
            Some(0)
        );

        let rainy_night = GameContext {
            hour: 23,
            rain: 0.5,
            ..GameContext::default()
        };
        assert_eq!(
            select_radio_vinheta_idx(&clips, &rainy_night, &cd, &[], 500.0, false, &mut rng),
            Some(2)
        );
    }

    #[test]
    fn contextual_vinheta_respects_cooldown_and_anti_repeat() {
        let clips = vec![
            mk_vinheta("geral_1", vec![VinhetaContext::General], None),
            mk_vinheta("geral_2", vec![VinhetaContext::General], None),
            mk_vinheta("noite_1", vec![VinhetaContext::Night], Some("Starboy")),
        ];
        let mut rng = 99u64;
        let mut cd = HashMap::new();
        cd.insert(VinhetaContext::Night, 280.0);

        let night = GameContext {
            hour: 22,
            ..GameContext::default()
        };
        // Only 20s since Night was used (< 220s cooldown), so Night clip is suppressed; plays General
        let first = select_radio_vinheta_idx(&clips, &night, &cd, &[], 300.0, false, &mut rng).unwrap();
        assert!(first == 0 || first == 1);

        // Anti-repeat prevents playing the same General clip twice in a row
        let recent = vec![clips[first].track.path.clone()];
        let second = select_radio_vinheta_idx(&clips, &night, &cd, &recent, 310.0, false, &mut rng).unwrap();
        assert_ne!(second, first);
        assert!(second == 0 || second == 1);
    }

    #[test]
    fn contextual_vinheta_live_moment_requires_specific_not_general() {
        let clips = vec![mk_vinheta("geral", vec![VinhetaContext::General], None)];
        let mut rng = 11u64;
        let ctx = GameContext {
            hour: 22,
            in_vehicle: true,
            speed_kmh: 160.0,
            ..GameContext::default()
        };
        assert_eq!(
            select_radio_vinheta_idx(&clips, &ctx, &HashMap::new(), &[], 500.0, true, &mut rng),
            None
        );
    }

    #[test]
    fn podcast_vinheta_selector_prefers_intro_and_outro() {
        let clips = vec![
            mk_vinheta("geral", vec![VinhetaContext::General], None),
            mk_vinheta("abertura", vec![VinhetaContext::PodcastIntro], None),
            mk_vinheta("encerramento", vec![VinhetaContext::PodcastOutro], None),
        ];
        let mut rng = 5u64;
        assert_eq!(
            select_podcast_vinheta_idx(&clips, VinhetaContext::PodcastIntro, &[], &mut rng),
            Some(1)
        );
        assert_eq!(
            select_podcast_vinheta_idx(&clips, VinhetaContext::PodcastOutro, &[], &mut rng),
            Some(2)
        );
    }

    #[test]
    fn compute_podcast_intro_lead_scales_cleanly() {
        assert_eq!(compute_podcast_intro_lead(0.0), 0.9);
        assert_eq!(compute_podcast_intro_lead(0.8), 0.35);
        assert!((compute_podcast_intro_lead(4.0) - 0.88).abs() < 1e-6);
        assert_eq!(compute_podcast_intro_lead(10.0), 1.4);
    }

    #[test]
    fn club_mode_disables_vinhetas_while_car_and_speaker_allow_them() {
        assert!(allow_vinhetas_for_mode(false, 0)); // CarCabin / Headphones
        assert!(!allow_vinhetas_for_mode(false, 2)); // SmallSpeaker / Parties (no DJ voices)
        assert!(!allow_vinhetas_for_mode(true, 0)); // in_club flag active
        assert!(!allow_vinhetas_for_mode(false, 1)); // ClubPA DSP active
        assert!(!allow_vinhetas_for_mode(true, 1)); // both active
    }

    #[test]
    fn vinheta_shuffle_bag_exhausts_all_unplayed_before_repeating() {
        let clips = vec![
            mk_vinheta("v0", vec![VinhetaContext::General], None),
            mk_vinheta("v1", vec![VinhetaContext::General], None),
            mk_vinheta("v2", vec![VinhetaContext::Night], None),
            mk_vinheta("v3", vec![VinhetaContext::Driving], None),
            mk_vinheta("v4", vec![VinhetaContext::Rain], None),
        ];
        let ctx = GameContext {
            hour: 22,
            rain: 0.5,
            in_vehicle: true,
            ..GameContext::default()
        };
        let mut rng = 42u64;
        let cd = HashMap::new();
        let clip_cd = HashMap::new();
        let mut recent = Vec::new();
        let mut seen = Vec::new();
        for _ in 0..clips.len() {
            let pick = select_radio_vinheta_idx_with_cooldown(
                &clips,
                &ctx,
                &cd,
                &clip_cd,
                &recent,
                1000.0,
                false,
                &mut rng,
            )
            .expect("should pick an unplayed clip");
            assert!(!seen.contains(&pick), "clip {pick} repeated before exhausting shuffle bag");
            seen.push(pick);
            push_recent_vinheta(&mut recent, clips[pick].track.path.clone());
        }
        assert_eq!(seen.len(), clips.len());
    }

    #[test]
    fn dj_stays_quiet_instead_of_talking_about_the_wrong_moment() {
        // Meio-dia com sol, falas comuns descansando: so sobram chuva, noite, madrugada e policia.
        let clips = vec![
            mk_vinheta("geral", vec![VinhetaContext::General], None),
            mk_vinheta("chuva", vec![VinhetaContext::Rain], None),
            mk_vinheta("noite", vec![VinhetaContext::Night], None),
            mk_vinheta("madrugada", vec![VinhetaContext::LateNight], None),
            mk_vinheta("policia", vec![VinhetaContext::Wanted], None),
        ];
        let mut heard = HashMap::new();
        heard.insert(clips[0].track.path.clone(), 990.0);
        let cd = HashMap::new();
        let mut pick = |hour: i32, rain: f32, wanted: i32| {
            let ctx = GameContext { hour, rain, wanted, in_vehicle: true, ..GameContext::default() };
            select_radio_vinheta_idx_with_cooldown(&clips, &ctx, &cd, &heard, &[], 1000.0, false, &mut 5u64)
        };
        assert_eq!(pick(12, 0.0, 0), None);
        assert_eq!(pick(12, 0.6, 0), Some(1));
        assert_eq!(pick(20, 0.0, 0), Some(2), "madrugada nao vale as 20h");
        assert_eq!(pick(12, 0.0, 2), Some(4));
        assert!(matches!(pick(2, 0.0, 0), Some(2 | 3)));
    }

    #[test]
    fn vinheta_clip_cooldown_blocks_early_replay() {
        let clips = vec![
            mk_vinheta("v0", vec![VinhetaContext::General], None),
            mk_vinheta("v1", vec![VinhetaContext::General], None),
        ];
        let ctx = GameContext::default();
        let cd = HashMap::new();
        let mut clip_cd = HashMap::new();
        let mut rng = 7u64;

        clip_cd.insert(clips[0].track.path.clone(), 500.0);
        // At t=600 (100s < 420s), only v1 can play
        assert_eq!(
            select_radio_vinheta_idx_with_cooldown(
                &clips, &ctx, &cd, &clip_cd, &[], 600.0, false, &mut rng
            ),
            Some(1)
        );

        // When all clips are within 420s cooldown, return None (skip rather than repeat early)
        clip_cd.insert(clips[1].track.path.clone(), 550.0);
        assert_eq!(
            select_radio_vinheta_idx_with_cooldown(
                &clips, &ctx, &cd, &clip_cd, &[], 600.0, false, &mut rng
            ),
            None
        );

        // At t=925 (425s >= 420s for v0), v0 becomes eligible again
        assert_eq!(
            select_radio_vinheta_idx_with_cooldown(
                &clips, &ctx, &cd, &clip_cd, &[], 925.0, false, &mut rng
            ),
            Some(0)
        );
    }

    #[test]
    fn long_joke_rests_three_listening_hours_while_short_id_rests_minutes() {
        let mut piada = mk_vinheta("piada", vec![VinhetaContext::General], None);
        piada.track.duration_secs = 17.0;
        let id_curta = mk_vinheta("id", vec![VinhetaContext::General], None);
        let clips = vec![piada, id_curta];
        let ctx = GameContext::default();
        let cd = HashMap::new();
        let mut clip_cd = HashMap::new();
        let mut rng = 11u64;

        // Ambas tocaram no minuto 1000 do relogio de escuta (pode ter sido em outra sessao).
        clip_cd.insert(clips[0].track.path.clone(), 1000.0);
        clip_cd.insert(clips[1].track.path.clone(), 1000.0);

        // 10 min depois: a curta ja pode, a piada longa nao.
        let pick = select_radio_vinheta_idx_with_cooldown(
            &clips, &ctx, &cd, &clip_cd, &[], 1600.0, false, &mut rng,
        );
        assert_eq!(pick, Some(1));

        // 2 h depois, com a curta acabando de tocar: ninguem pode, o DJ fica quieto em vez de repetir.
        clip_cd.insert(clips[1].track.path.clone(), 1000.0 + 7200.0);
        assert_eq!(
            select_radio_vinheta_idx_with_cooldown(
                &clips, &ctx, &cd, &clip_cd, &[], 1000.0 + 7200.0 + 60.0, false, &mut rng
            ),
            None
        );

        // Passadas as 3 h de escuta, a piada volta.
        let later = 1000.0 + VINHETA_LONG_REST_SECS + 1.0;
        clip_cd.insert(clips[1].track.path.clone(), later);
        assert_eq!(
            select_radio_vinheta_idx_with_cooldown(
                &clips, &ctx, &cd, &clip_cd, &[], later, false, &mut rng
            ),
            Some(0)
        );
    }

    #[test]
    fn first_vinheta_after_reopening_game_is_not_the_same_one_again() {
        // Relato de jogador: "a primeira vinheta sempre rolava toda vez que eu abria o jogo".
        // Causa: a vinheta do momento (manha) sempre vence a geral e a memoria zerava ao abrir.
        let mut manha = mk_vinheta("manha_cafe", vec![VinhetaContext::Morning], None);
        manha.track.duration_secs = 17.0;
        let mut geral = mk_vinheta("geral", vec![VinhetaContext::General], None);
        geral.track.duration_secs = 17.0;
        let clips = vec![manha, geral];
        let ctx = GameContext { hour: 8, ..GameContext::default() };
        let cd = HashMap::new();
        let mut rng = 3u64;

        // Sessao 1: comeca de manha e toca a vinheta da manha.
        let first = select_radio_vinheta_idx_with_cooldown(
            &clips, &ctx, &cd, &HashMap::new(), &[], 120.0, false, &mut rng,
        );
        assert_eq!(first, Some(0));

        // Fecha e abre o jogo 10 min de escuta depois: o diario devolve quando ela tocou.
        let mut diary = HashMap::new();
        diary.insert(clips[0].track.path.clone(), 120.0);
        let after_reopen = select_radio_vinheta_idx_with_cooldown(
            &clips, &ctx, &cd, &diary, &[], 720.0, false, &mut rng,
        );
        assert_eq!(after_reopen, Some(1), "a vinheta da manha nao pode abrir a sessao de novo");
    }

    #[test]
    fn listener_diary_prune_drops_rested_and_future_entries() {
        let mut heard = HashMap::new();
        heard.insert("recente".to_string(), 9_000.0);
        heard.insert("descansou".to_string(), 9_000.0 - VINHETA_LONG_REST_SECS - 1.0);
        heard.insert("futuro".to_string(), 99_999.0);
        prune_heard_at(&mut heard, 10_000.0);
        assert!(heard.contains_key("recente"));
        assert!(!heard.contains_key("descansou"));
        assert!(!heard.contains_key("futuro"));
    }

    #[test]
    fn smart_env_gate_blocks_car_tags_on_speaker_and_headphones_and_blocks_all_in_club() {
        let speaker_ctx = GameContext {
            speaker_active: true,
            speed_kmh: 150.0,
            ..GameContext::default()
        };
        assert!(!is_context_allowed_in_env(VinhetaContext::Speaker, &speaker_ctx, 2));
        assert!(!is_context_allowed_in_env(VinhetaContext::General, &speaker_ctx, 2));
        assert!(!is_context_allowed_in_env(VinhetaContext::Driving, &speaker_ctx, 2));
        assert!(!is_context_allowed_in_env(VinhetaContext::RareCar, &speaker_ctx, 2));
        assert!(!is_context_allowed_in_env(VinhetaContext::Headphones, &speaker_ctx, 2));
        assert!(!is_context_allowed_in_env(VinhetaContext::General, &speaker_ctx, 0));

        let phone_ctx = GameContext {
            headphones_active: true,
            in_vehicle: false,
            ..GameContext::default()
        };
        assert!(is_context_allowed_in_env(VinhetaContext::Headphones, &phone_ctx, 0));
        assert!(is_context_allowed_in_env(VinhetaContext::Wanted, &phone_ctx, 0));
        assert!(!is_context_allowed_in_env(VinhetaContext::Speaker, &phone_ctx, 0));
        assert!(!is_context_allowed_in_env(VinhetaContext::Driving, &phone_ctx, 0));

        let club_ctx = GameContext {
            in_club: true,
            speaker_active: true,
            ..GameContext::default()
        };
        assert!(!is_context_allowed_in_env(VinhetaContext::General, &club_ctx, 1));
        assert!(!is_context_allowed_in_env(VinhetaContext::Speaker, &club_ctx, 0));
    }

    #[test]
    fn rare_car_smooth_rule_immediate_early_and_queued_mid_song() {
        assert_eq!(
            decide_rare_car_action(true, true, true, 101, &[], 500.0, 0.0, 480.0, 8.0, 100.0),
            RareCarAction::TriggerNow
        );
        assert_eq!(
            decide_rare_car_action(true, true, true, 102, &[], 500.0, 0.0, 480.0, 75.0, 100.0),
            RareCarAction::QueueOutro
        );
        assert_eq!(
            decide_rare_car_action(false, true, true, 103, &[], 500.0, 0.0, 480.0, 4.0, 100.0),
            RareCarAction::Ignore
        );
    }

    #[test]
    fn rare_car_memory_prevents_retrigger_for_same_vehicle() {
        let seen = vec![777u64, 888u64];
        assert_eq!(
            decide_rare_car_action(true, true, true, 777, &seen, 900.0, 0.0, 480.0, 3.0, 100.0),
            RareCarAction::Ignore
        );
        assert_eq!(
            decide_rare_car_action(true, true, true, 999, &seen, 900.0, 0.0, 480.0, 3.0, 100.0),
            RareCarAction::TriggerNow
        );
    }

    #[test]
    fn grid_row_follows_the_wheel_mode() {
        let live = [false, true, false, true, true];
        assert_eq!(stations_shown_in_mode("mundo", live.into_iter()), vec![1, 3, 4]);
        for mode in ["quatro", "todas", "original"] {
            assert_eq!(stations_shown_in_mode(mode, live.into_iter()), vec![0, 2]);
        }
    }

    #[test]
    fn visible_tile_window_pages_past_12_stations_and_filters_by_category() {
        let cats = vec![
            "Décadas", "Décadas", "Eletrônica", "Eletrônica",
            "Brasil", "Brasil", "Treino", "Treino",
            "Eletrônica", "Brasil", "Clima", "Brasil",
            "Anime", "Rock",
        ];
        assert_eq!(
            compute_visible_tile_slots(&cats, 0, 0, MAX_TILE_SLOTS),
            (0..12).map(|i| (i, i)).collect::<Vec<_>>()
        );
        // Scrolling to row 1 shifts by GRID_COLS (6), clamped to len - MAX_TILE_SLOTS = 2,
        // and preserves each station's stable slot (pos % MAX_TILE_SLOTS).
        assert_eq!(
            compute_visible_tile_slots(&cats, 0, 1, MAX_TILE_SLOTS),
            (2..14).map(|i| (i % MAX_TILE_SLOTS, i)).collect::<Vec<_>>()
        );
        assert_eq!(
            compute_visible_tile_slots(&cats, 0, 2, MAX_TILE_SLOTS),
            (2..14).map(|i| (i % MAX_TILE_SLOTS, i)).collect::<Vec<_>>()
        );
        // Category index for "Anime" (Todas=0, Décadas=1, Eletrônica=2, Brasil=3, Treino=4, Clima=5, Anime=6)
        assert_eq!(compute_visible_tile_slots(&cats, 6, 0, MAX_TILE_SLOTS), vec![(0, 12)]);
    }

    #[test]
    fn visible_tile_slots_cover_every_page_with_unique_stable_slots() {
        use std::collections::{HashMap, HashSet};

        for count in [13usize, 18, 24, 35, 47, 48, 49, 64] {
            let cats: Vec<&str> = vec!["Todas"; count];
            let max_scroll = count.div_ceil(GRID_COLS).saturating_sub(1);
            let mut prev_map: Option<HashMap<usize, usize>> = None;

            for scroll_row in 0..=max_scroll {
                let slots = compute_visible_tile_slots(&cats, 0, scroll_row, MAX_TILE_SLOTS);
                let mut seen_slots = HashSet::new();
                let mut cur_map = HashMap::new();

                for &(slot, sidx) in &slots {
                    assert!(
                        slot < MAX_TILE_SLOTS,
                        "count={count} scroll_row={scroll_row}: slot {slot} out of bounds"
                    );
                    assert!(
                        seen_slots.insert(slot),
                        "count={count} scroll_row={scroll_row}: duplicate slot {slot}"
                    );
                    cur_map.insert(sidx, slot);
                }

                let vis_start = scroll_row * GRID_COLS;
                let vis_end = (vis_start + GRID_COLS).min(count);
                for vis_idx in vis_start..vis_end {
                    assert!(
                        cur_map.contains_key(&vis_idx),
                        "count={count} scroll_row={scroll_row}: missing visible station {vis_idx}"
                    );
                }

                if let Some(ref prev) = prev_map {
                    if matches!(scroll_row, 1 | 5 | 6) {
                        for (&sidx, &slot) in &cur_map {
                            if let Some(&prev_slot) = prev.get(&sidx) {
                                assert_eq!(
                                    slot, prev_slot,
                                    "count={count} scroll_row={scroll_row}: station {sidx} changed slot {prev_slot} -> {slot}"
                                );
                            }
                        }
                    }
                }
                prev_map = Some(cur_map);
            }
        }
    }

    struct PanickingSource {
        count: usize,
    }

    impl Iterator for PanickingSource {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            self.count += 1;
            if self.count > 4 {
                panic!("simulated symphonia frame panic");
            }
            Some(0.25)
        }
    }

    impl Source for PanickingSource {
        fn current_frame_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> u16 {
            2
        }
        fn sample_rate(&self) -> u32 {
            48_000
        }
        fn total_duration(&self) -> Option<Duration> {
            None
        }
    }

    /// Steady-state gain (dB) of the BS.1770 K-weighting at `freq` for a 48 kHz sine.
    fn k_weight_gain_db(freq: f32) -> f32 {
        let sr = 48_000u32;
        let mut f = [Biquad::k_shelf(sr), Biquad::k_highpass(sr)];
        let n = 48_000 * 2;
        let (mut e_in, mut e_out) = (0.0f64, 0.0f64);
        for i in 0..n {
            let x = (core::f32::consts::TAU * freq * i as f32 / sr as f32).sin();
            let s1 = f[0].tick(x);
            let y = f[1].tick(s1);
            if i > n / 2 {
                e_in += (x * x) as f64;
                e_out += (y * y) as f64;
            }
        }
        (10.0 * (e_out / e_in).log10()) as f32
    }

    #[test]
    fn k_weighting_matches_itu_bs1770_reference_curve() {
        // Response of the official ITU-R BS.1770-4 48 kHz coefficients (computed with
        // scipy.signal.freqz): 20 Hz -13.275, 100 Hz -1.133, 1 kHz +0.698, 10 kHz +4.042 dB.
        for (f, want) in [(20.0, -13.275), (100.0, -1.133), (1_000.0, 0.698), (10_000.0, 4.042)] {
            let got = k_weight_gain_db(f);
            assert!((got - want).abs() < 0.15, "{f} Hz: got {got:.3} dB, want {want} dB");
        }
    }

    fn kms_to_lufs(ms: f32) -> f32 {
        -0.691 + 10.0 * ms.log10()
    }

    #[test]
    fn integrated_loudness_matches_bs1770_calibration_tone() {
        // BS.1770-4: a 0 dBFS 1 kHz sine on ONE channel reads -3.01 LKFS.
        let sr = 48_000u32;
        let n = sr as usize * 5;
        let one_ch = (0..n).flat_map(|i| {
            let s = (core::f32::consts::TAU * 1_000.0 * i as f32 / sr as f32).sin();
            [s, 0.0]
        });
        let l = kms_to_lufs(integrated_kms(one_ch, 2, sr).unwrap());
        assert!((l + 3.01).abs() < 0.05, "got {l:.3} LKFS");
        // Same tone -20 dB on both channels: -3.01 + 3.01 - 20 = -20.0 LKFS.
        let both = (0..n).flat_map(|i| {
            let s = 0.1 * (core::f32::consts::TAU * 1_000.0 * i as f32 / sr as f32).sin();
            [s, s]
        });
        let l = kms_to_lufs(integrated_kms(both, 2, sr).unwrap());
        assert!((l + 20.0).abs() < 0.05, "got {l:.3} LKFS");
        // Digital silence is gated out entirely.
        assert!(integrated_kms(std::iter::repeat(0.0).take(n * 2), 2, sr).is_none());
    }

    #[test]
    fn voice_gain_puts_clip_at_music_target_plus_bias() {
        let kms = AGC_TARGET_KMS * 0.25; // clip 6 dB below target
        let g = voice_static_gain(kms);
        let want = 2.0 * 10f32.powf((VOICE_BIAS_DB + AGC_EQUILIBRIUM_OFFSET_DB) / 20.0);
        assert!((g - want).abs() < 1e-4);
        assert!(voice_static_gain(1e-12) <= AGC_MAX_GAIN, "never unbounded boost");
    }

    #[test]
    fn k_weighting_coefficients_equal_itu_table_at_48k() {
        let s = Biquad::k_shelf(48_000);
        let h = Biquad::k_highpass(48_000);
        let close = |a: f32, b: f64| (a as f64 - b).abs() < 1e-5;
        assert!(close(s.b0, 1.53512485958697) && close(s.b1, -2.69169618940638));
        assert!(close(s.b2, 1.19839281085285));
        assert!(close(s.a1, -1.69065929318241) && close(s.a2, 0.73248077421585));
        assert!(close(h.a1, -1.99004745483398) && close(h.a2, 0.99007225036621));
    }

    #[test]
    fn soft_limit_is_transparent_below_knee_and_bounded_above() {
        for &x in &[0.0f32, 0.1, -0.3, 0.5, -0.79, 0.8] {
            assert_eq!(soft_limit(x), x, "must not color {x}");
        }
        let mut prev = soft_limit(0.8);
        for i in 1..=400 {
            let x = 0.8 + i as f32 * 0.01; // up to 4.8 (≈ +15.6 dB over full scale)
            let y = soft_limit(x);
            assert!(y > prev - 1e-7, "monotonic");
            assert!(y <= 1.0, "never exceeds full scale");
            assert_eq!(soft_limit(-x), -y, "symmetric");
            prev = y;
        }
        assert_eq!(soft_limit(f32::NAN), 0.0);
        assert_eq!(soft_limit(f32::INFINITY), 0.0);
    }

    #[test]
    fn downmix_keeps_centre_drops_lfe_and_never_exceeds_full_scale() {
        // 5.1 centre-only (vocal) must be heard equally on both sides.
        let (l, r) = downmix_to_stereo(&[0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        assert!(l > 0.25 && (l - r).abs() < 1e-6);
        // LFE alone is dropped (ITU fold-down).
        assert_eq!(downmix_to_stereo(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0]), (0.0, 0.0));
        // Every channel at full scale stays within ±1.0 on all supported layouts.
        for n in 3..=8 {
            let frame = vec![1.0f32; n];
            let (l, r) = downmix_to_stereo(&frame);
            assert!(l <= 1.0 + 1e-6 && r <= 1.0 + 1e-6, "{n} ch overflow: {l} {r}");
        }
        assert_eq!(downmix_to_stereo(&[0.3, -0.2]), (0.3, -0.2));
        assert_eq!(downmix_to_stereo(&[0.4]), (0.4, 0.4));
    }

    #[test]
    fn car_contour_cutoff_is_sample_rate_independent() {
        // Same cutoff (16.5 kHz) must give the same -3 dB point at 44.1 and 48 kHz.
        let fc_from = |sr: u32| {
            let a = one_pole_alpha(16_500.0, sr);
            -(1.0 - a).ln() * sr as f32 / core::f32::consts::TAU
        };
        assert!((fc_from(44_100) - 16_500.0).abs() < 1.0);
        assert!((fc_from(48_000) - 16_500.0).abs() < 1.0);
    }

    struct ConstMultichannel {
        frame: Vec<f32>,
        idx: usize,
        left: usize,
    }

    impl Iterator for ConstMultichannel {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            if self.left == 0 {
                return None;
            }
            self.left -= 1;
            // 1 kHz square wave at 48 kHz (DC would be removed by the 35 Hz high-pass).
            let frame_no = self.left / self.frame.len();
            let sign = if (frame_no / 24) % 2 == 0 { 1.0 } else { -1.0 };
            let v = self.frame[self.idx] * sign;
            self.idx = (self.idx + 1) % self.frame.len();
            Some(v)
        }
    }

    impl Source for ConstMultichannel {
        fn current_frame_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> u16 {
            self.frame.len() as u16
        }
        fn sample_rate(&self) -> u32 {
            48_000
        }
        fn total_duration(&self) -> Option<Duration> {
            None
        }
    }

    #[test]
    fn spatial_source_outputs_stereo_with_centre_from_5_1_file() {
        let ctrl = Arc::new(SpatialControl::new());
        let src = ConstMultichannel {
            frame: vec![0.0, 0.0, 0.5, 0.0, 0.0, 0.0],
            idx: 0,
            left: 6 * 48_000,
        };
        let mut sp = SpatialSource::new(src, ctrl, 0.0, 100.0, false);
        assert_eq!(sp.channels(), 2);
        let out: Vec<f32> = sp.by_ref().collect();
        assert_eq!(out.len(), 2 * 48_000, "one stereo frame per 5.1 frame");
        let half = &out[out.len() / 2..];
        let peak_l = half.iter().step_by(2).fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak_l > 0.05, "centre (vocal) channel must be audible, peak={peak_l}");
        for pair in half.chunks(2) {
            assert!((pair[0] - pair[1]).abs() < 1e-5, "centre must be phantom-centred");
        }
    }

    /// Volume de um tom puro depois do modo 6 (carro ouvido de fora), com o corte do jogo.
    fn car_tone(hz: f32, lpf: u32, hpf: u32) -> f32 {
        let ctrl = Arc::new(SpatialControl::new());
        ctrl.set_full(0.0, 0.0, 1.0, 6, 0.0);
        ctrl.set_native_filters(lpf, hpf);
        ctrl.set_native_q((0.707, 0.707));
        let sr = 48_000u32;
        let tone: Vec<f32> = (0..sr * 3).flat_map(|i| {
            let v = 0.4 * (std::f32::consts::TAU * hz * i as f32 / sr as f32).sin();
            [v, v]
        }).collect();
        let out: Vec<f32> = SpatialSource::new(rodio::buffer::SamplesBuffer::new(2, sr, tone), ctrl, 0.0, 100.0, false).collect();
        let tail = &out[out.len() - 48_000..];
        assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.2));
        (tail.iter().map(|v| v * v).sum::<f32>() / tail.len() as f32).sqrt()
    }

    #[test]
    fn carro_de_fora_corta_como_o_jogo_e_o_nivelador_nao_desfaz() {
        let db = |a: f32, b: f32| 20.0 * (a / b).log10();
        // Fechado (corte em 400 Hz, dois polos): 4 kHz cai uns 40 dB e o grave passa inteiro.
        let high = db(car_tone(4_000.0, 400, 0), car_tone(4_000.0, 0, 0));
        assert!((-44.0..=-36.0).contains(&high), "{high}");
        let low = db(car_tone(100.0, 400, 0), car_tone(100.0, 0, 0));
        assert!(low.abs() < 1.0, "{low}");
        // Corte de grave: 50 Hz com corte em 200 Hz cai uns 24 dB.
        let sub = db(car_tone(50.0, 0, 200), car_tone(50.0, 0, 0));
        assert!((-27.0..=-21.0).contains(&sub), "{sub}");
    }

    #[test]
    fn spatial_source_catches_inner_decoder_panic_gracefully() {
        let ctrl = Arc::new(SpatialControl::new());
        let mut src = SpatialSource::new(PanickingSource { count: 0 }, ctrl, 0.0, 100.0, false);
        let mut collected = Vec::new();
        while let Some(s) = src.next() {
            collected.push(s);
            if collected.len() > 20 {
                break;
            }
        }
        assert!(!collected.is_empty());
        assert!(collected.len() <= 4);
    }

    #[test]
    fn coalesce_cmd_batch_merges_ui_state_and_collapses_rapid_tuning() {
        let batch = vec![
            PlayerCmd::Select {
                station: "01_CDR_2000".into(),
                toggle: true,
                after_current: false,
            },
            PlayerCmd::SetUiState {
                wheel_slots: Some(vec!["01_CDR_2000".into()]),
                modal_open: Some(true),
                modal_target: None,
                modal_idx: Some(2),
                mission_sound: None,
                car_voices: None,
                wheel_mode: None,
                f3_section: None,
                extras_idx: None,
                wx_boost: None,
                storm_sky: None,
                no_heat_haze: None,
                menu_music: None,
                varied_login: None,
                immersion_mode: None,
                smart_trunk_mode: None,
            },
            PlayerCmd::Select {
                station: "03_SubZero_140".into(),
                toggle: true,
                after_current: false,
            },
            PlayerCmd::SetUiState {
                wheel_slots: None,
                modal_open: Some(false),
                modal_target: Some("".into()),
                modal_idx: None,
                mission_sound: None,
                car_voices: None,
                wheel_mode: None,
                f3_section: None,
                extras_idx: None,
                wx_boost: None,
                storm_sky: None,
                no_heat_haze: None,
                menu_music: None,
                varied_login: None,
                immersion_mode: None,
                smart_trunk_mode: None,
            },
            PlayerCmd::Next,
            PlayerCmd::Next,
            PlayerCmd::Prev,
            PlayerCmd::Next,
            PlayerCmd::Next,
            PlayerCmd::SetDuck {
                native_lq: 0.0,
                native_hq: 0.0,
                factor: 0.5,
                auto_pause: false,
                game_paused: false,
                car_only: None,
                pan: 0.0,
                muffle: 0.0,
                acoustic_mode: 0,
                reverb: 0.0,
                native_lpf: 0,
                native_hpf: 0,
                fm_static: 0.0,
                eq0_hz: 0,
                eq0_db: 0.0,
                eq0_q: 1.0,
                eq1_hz: 0,
                eq1_db: 0.0,
                eq1_q: 1.0,
            },
            PlayerCmd::SetDuck {
                native_lq: 0.0,
                native_hq: 0.0,
                factor: 1.0,
                auto_pause: false,
                game_paused: false,
                car_only: None,
                pan: 0.0,
                muffle: 0.0,
                acoustic_mode: 0,
                reverb: 0.0,
                native_lpf: 0,
                native_hpf: 0,
                fm_static: 0.0,
                eq0_hz: 0,
                eq0_db: 0.0,
                eq0_q: 1.0,
                eq1_hz: 0,
                eq1_db: 0.0,
                eq1_q: 1.0,
            },
        ];

        let out = coalesce_cmd_batch(batch);
        assert_eq!(out.len(), 4);
        assert!(matches!(
            &out[0],
            PlayerCmd::Select { station, toggle: true, .. } if station == "03_SubZero_140"
        ));
        assert!(matches!(
            &out[1],
            PlayerCmd::SetUiState {
                wheel_slots: Some(ws),
                modal_open: Some(false),
                modal_target: Some(mt),
                modal_idx: Some(2),
                ..
            } if ws == &vec!["01_CDR_2000".to_string()] && mt.is_empty()
        ));
        assert!(matches!(&out[2], PlayerCmd::StepDelta { delta: 3 }));
        assert!(matches!(
            &out[3],
            PlayerCmd::SetDuck { factor, .. } if (*factor - 1.0).abs() < 1e-5
        ));
    }

    struct VecStereoSource {
        data: Vec<f32>,
        idx: usize,
        sample_rate: u32,
    }

    impl VecStereoSource {
        fn new(samples_interleaved: Vec<f32>, sample_rate: u32) -> Self {
            Self {
                data: samples_interleaved,
                idx: 0,
                sample_rate,
            }
        }
    }

    impl Iterator for VecStereoSource {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            let v = self.data.get(self.idx).copied()?;
            self.idx += 1;
            Some(v)
        }
    }

    impl Source for VecStereoSource {
        fn current_frame_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> u16 {
            2
        }
        fn sample_rate(&self) -> u32 {
            self.sample_rate
        }
        fn total_duration(&self) -> Option<Duration> {
            Some(Duration::from_secs_f64(
                (self.data.len() / 2) as f64 / self.sample_rate as f64,
            ))
        }
    }

    #[test]
    fn leading_silence_detector_skips_long_intro_and_keeps_normal_start() {
        let sr = 48_000usize;
        // 1) Normal song: 0.4s near-silence + loud tone -> returns 0.0 (no skip)
        let mut normal = vec![0.002f32; (sr as f64 * 0.4) as usize * 2];
        normal.extend(vec![0.4f32; sr * 2]);
        let skip_normal = detect_leading_silence_in_source(
            VecStereoSource::new(normal, sr as u32),
            16.0,
        );
        assert_eq!(skip_normal, 0.0);

        // 2) Long silent/quiet intro: 6.0s of -46 dBFS noise + loud hit -> returns ~5.8s
        let mut long_intro = vec![0.005f32; sr * 6 * 2];
        long_intro.extend(vec![0.4f32; sr * 2]);
        let skip_long = detect_leading_silence_in_source(
            VecStereoSource::new(long_intro, sr as u32),
            16.0,
        );
        assert!(
            (skip_long - 5.8).abs() <= 0.1,
            "expected ~5.8s skip, got {skip_long}"
        );
    }

    #[test]
    fn outro_silence_trimmer_cuts_long_quiet_tail_early() {
        let sr = 48_000usize;
        // 35s track: 10s audible (0.5 amplitude), then 25s quiet hiss (0.006, ~ -44 dBFS)
        let mut samples = Vec::with_capacity(sr * 35 * 2);
        samples.extend(std::iter::repeat(0.5f32).take(sr * 10 * 2));
        samples.extend(std::iter::repeat(0.006f32).take(sr * 25 * 2));

        let ctrl = Arc::new(SpatialControl::new());
        let src = SpatialSource::new(
            VecStereoSource::new(samples, sr as u32),
            ctrl,
            0.0,
            35.0,
            true,
        );
        let out_samples = src.count();
        let out_secs = (out_samples / 2) as f64 / sr as f64;
        assert!(
            out_secs >= 10.5 && out_secs < 14.0,
            "expected quiet outro cut between 10.5s and 14.0s, got {out_secs:.2}s"
        );
    }

    #[test]
    fn outro_silence_trimmer_does_not_cut_podcasts_without_smooth_fade() {
        let sr = 48_000usize;
        let mut samples = Vec::with_capacity(sr * 30 * 2);
        samples.extend(std::iter::repeat(0.4f32).take(sr * 5 * 2));
        samples.extend(std::iter::repeat(0.001f32).take(sr * 25 * 2));

        let ctrl = Arc::new(SpatialControl::new());
        let src = SpatialSource::new(
            VecStereoSource::new(samples, sr as u32),
            ctrl,
            0.0,
            30.0,
            false,
        );
        let out_secs = (src.count() / 2) as f64 / sr as f64;
        assert!(
            (out_secs - 30.0).abs() < 0.05,
            "podcast/non-smooth track should not be trimmed early, got {out_secs:.2}s"
        );
    }

    #[test]
    fn air_jump_waits_for_landing_and_slow_mo_exit_and_suppresses_crash() {
        let mut t = AirJumpTracker::default();
        // No ar com stunt jump e camera lenta: nada pousa ainda.
        assert_eq!(t.update(true, true, true, true, 10.0), None);
        assert_eq!(t.update(true, true, true, true, 13.0), None);
        // Tocou o chao mas a camera lenta ainda termina: salto continua aberto.
        assert_eq!(t.update(true, false, true, true, 13.5), None);
        // Saiu da camera lenta: pousou, 4 s no ar, acrobacia; a batida do pouso fica abafada 3 s.
        let landed = t.update(true, false, false, false, 14.0).expect("pousou");
        assert!(landed.stunt);
        assert!((landed.airtime - 4.0).abs() < 1e-9);
        assert!(t.is_crash_suppressed(16.9));
        assert!(!t.is_crash_suppressed(17.1));

        // Agendado para 5 s depois do pouso: antes disso o DJ fica quieto.
        t.schedule(landed, 0.0, 5.0);
        assert!(!t.is_ready(true, false, false, false, true, 15.0));
        assert!(t.is_ready(true, false, false, false, true, 19.0));
        // Sem calma (batida recente) ou de novo no ar: espera.
        assert!(!t.is_ready(true, false, false, false, false, 19.0));
        assert!(!t.is_ready(true, true, false, false, true, 19.0));
        t.consume_ready();
        assert!(!t.is_ready(true, false, false, false, true, 19.5));
    }

    #[test]
    fn air_jump_ignores_slow_mo_or_stunt_flag_with_car_on_the_ground() {
        // Relato: carro parado na garagem e a vinheta de salto tocou.
        let mut t = AirJumpTracker::default();
        // Roda de armas/radio ou menu deixa a camera lenta por varios segundos, carro no chao.
        assert_eq!(t.update(true, false, false, true, 50.0), None);
        assert_eq!(t.update(true, false, false, true, 53.0), None);
        assert_eq!(t.update(true, false, false, false, 54.0), None);
        assert!(!t.is_crash_suppressed(54.5));
        // Flag de stunt jump vinda do jogo sem o carro sair do chao tambem nao conta.
        assert_eq!(t.update(true, false, true, false, 60.0), None);
        assert_eq!(t.update(true, false, false, false, 62.0), None);
        assert!(!t.is_ready(true, false, false, false, true, 70.0));
    }

    #[test]
    fn air_jump_small_bumps_ignored_and_chance_gates_normal_jumps() {
        let mut t = AirJumpTracker::default();
        // Lombada (0.8 s no ar): nunca comenta, mesmo com sorteio favoravel.
        t.update(true, true, false, false, 20.0);
        let bump = t.update(true, false, false, false, 20.8).unwrap();
        t.schedule(bump, 0.0, 3.0);
        assert!(!t.is_ready(true, false, false, false, true, 25.0));

        // Salto normal (2 s): chance de 50%; sorteio 0.7 perde, 0.3 ganha.
        t.update(true, true, false, false, 30.0);
        let normal = t.update(true, false, false, false, 32.0).unwrap();
        t.schedule(normal, 0.7, 3.0);
        assert!(!t.is_ready(true, false, false, false, true, 36.0));
        t.schedule(normal, 0.3, 3.0);
        assert!(t.is_ready(true, false, false, false, true, 36.0));
    }

    #[test]
    fn air_jump_chained_jumps_merge_and_gives_up_when_calm_never_comes() {
        let mut t = AirJumpTracker::default();
        t.update(true, true, false, false, 100.0);
        let first = t.update(true, false, false, false, 102.0).unwrap();
        t.schedule(first, 0.0, 4.0);
        // Antes de falar, outro salto (pequeno): vira um comentario so e a espera recomeca.
        t.update(true, true, false, false, 104.0);
        assert!(!t.is_ready(true, true, false, false, true, 105.0));
        let second = t.update(true, false, false, false, 105.0).unwrap();
        t.schedule(second, 0.99, 4.0);
        assert!(!t.is_ready(true, false, false, false, true, 107.0));
        assert!(t.is_ready(true, false, false, false, true, 109.5));

        // Sem calma ate 20 s depois do pouso: desiste em vez de comentar atrasado.
        assert!(!t.is_ready(true, false, false, false, false, 120.0));
        assert!(!t.is_ready(true, false, false, false, true, 125.5));
        assert!(!t.is_ready(true, false, false, false, true, 126.0));
    }

    #[test]
    fn hook_song_starts_near_the_intro() {
        for r in 0..200u64 {
            let off = hook_start_offset(200.0, r);
            assert!((4.0..=16.0).contains(&off), "offset {off}");
        }
        // vinheta curta / faixa minuscula: comeca do zero
        assert_eq!(hook_start_offset(20.0, 7), 0.0);
    }

    #[test]
    fn dj_stays_quiet_during_game_dialogue_and_a_bit_after() {
        // Lucia falando agora: DJ quieto.
        assert!(dialogue_blocks_dj(true, 100.0, 100.0));
        // Conversa acabou ha 2 s: ainda espera.
        assert!(dialogue_blocks_dj(false, 100.0, 102.0));
        // Passados 4 s: pode voltar a falar.
        assert!(!dialogue_blocks_dj(false, 100.0, 104.1));
        // Sem dialogo na sessao: livre.
        assert!(!dialogue_blocks_dj(false, -999.0, 10.0));
    }

    #[test]
    fn set_context_accepts_old_scripts_without_dialogue_field() {
        let cmd: PlayerCmd = serde_json::from_str(
            r#"{"action":"set_context","hour":8,"in_vehicle":true}"#,
        )
        .expect("script antigo ainda funciona");
        match cmd {
            PlayerCmd::SetContext { dialogue, in_vehicle, .. } => {
                assert!(!dialogue);
                assert!(in_vehicle);
            }
            _ => panic!("esperava SetContext"),
        }
        let cmd: PlayerCmd =
            serde_json::from_str(r#"{"action":"set_context","dialogue":true}"#).unwrap();
        assert!(matches!(cmd, PlayerCmd::SetContext { dialogue: true, .. }));
    }

    #[test]
    fn air_jump_leaving_car_drops_pending_comment() {
        let mut t = AirJumpTracker::default();
        t.update(true, true, true, false, 0.0);
        let j = t.update(true, false, false, false, 3.0).unwrap();
        t.schedule(j, 0.0, 3.0);
        t.update(false, false, false, false, 4.0);
        assert!(!t.is_ready(true, false, false, false, true, 7.0));
    }

    #[test]
    fn balanced_spatial_pan_keeps_both_ears_audible_and_steady_loudness() {
        // Center pan is strictly unity for both modes
        let (cl0, cr0) = balanced_spatial_pan_gains(0.0, 0);
        let (cl1, cr1) = balanced_spatial_pan_gains(0.0, 1);
        assert!((cl0 - 1.0).abs() < 1e-5 && (cr0 - 1.0).abs() < 1e-5);
        assert!((cl1 - 1.0).abs() < 1e-5 && (cr1 - 1.0).abs() < 1e-5);

        // Extreme pan on car/speaker (mode 0/2): right ear louder, left ear stays natural
        let (gl, gr) = balanced_spatial_pan_gains(1.0, 0);
        assert!(gr > gl);
        assert!(gl >= 0.58, "far ear too quiet: {gl}");
        assert!(gr <= 1.18, "near ear too hot: {gr}");
        let rms = ((gl * gl + gr * gr) * 0.5).sqrt();
        assert!((0.90..=1.02).contains(&rms), "unbalanced total RMS: {rms}");

        // Extreme pan in club (mode 1): even gentler enveloping balance
        let (gl_c, gr_c) = balanced_spatial_pan_gains(1.0, 1);
        assert!(gl_c >= 0.72, "club far ear too quiet: {gl_c}");
        assert!(gr_c <= 1.15, "club near ear too hot: {gr_c}");

        // Symmetry check
        let (l_neg, r_neg) = balanced_spatial_pan_gains(-0.8, 0);
        let (l_pos, r_pos) = balanced_spatial_pan_gains(0.8, 0);
        assert!((l_neg - r_pos).abs() < 1e-5 && (r_neg - l_pos).abs() < 1e-5);
    }

    #[test]
    fn club_crossfade_triggers_only_in_club_near_outro_window() {
        // Not in club -> false
        assert!(!should_start_club_crossfade((false, false), false, true, false, 180.0, 177.0, 177.0, (false, false, true)));
        // Vinheta playing -> false
        assert!(!should_start_club_crossfade((true, true), true, true, false, 180.0, 177.0, 177.0, (false, false, true)));
        // No active sink or already crossfading -> false
        assert!(!should_start_club_crossfade((true, true), false, false, false, 180.0, 177.0, 177.0, (false, false, true)));
        assert!(!should_start_club_crossfade((true, true), false, true, true, 180.0, 177.0, 177.0, (false, false, true)));
        // Track too short -> false
        assert!(!should_start_club_crossfade((true, true), false, true, false, 20.0, 17.0, 17.0, (false, false, true)));
        // Too early (> 8.5s left, < 2:15 played) or too late (<= 0.8s left) -> false
        assert!(!should_start_club_crossfade((true, true), false, true, false, 140.0, 128.0, 128.0, (false, false, true)));
        assert!(!should_start_club_crossfade((true, true), false, true, false, 140.0, 139.4, 139.4, (false, false, true)));
        // Right in the 8s DJ mix outro window (8.5s >= rem > 0.8s) -> true
        assert!(should_start_club_crossfade((true, true), false, true, false, 140.0, 132.0, 132.0, (false, false, true)));
        assert!(should_start_club_crossfade((true, true), false, true, false, 140.0, 138.0, 138.0, (false, false, true)));
    }

    #[test]
    fn club_2x2_classifiers_separate_intl_hits_and_funks() {
        // Famous international club hits -> Intl pool (not Funk)
        assert!(is_club_intl_hit_track("04_Afterhours", "Wake Me Up", "Avicii", "Avicii - Wake Me Up.ogg", 240.0));
        assert!(!is_club_funk_track("04_Afterhours", "Wake Me Up", "Avicii", "Avicii - Wake Me Up.ogg"));
        assert!(is_club_intl_hit_track("09_Balada_VIP", "The Hills (RL Grime Remix)", "The Weeknd", "The Weeknd - The Hills.ogg", 271.0));
        assert!(is_club_intl_hit_track("04_Afterhours", "I Need Your Love", "Calvin Harris", "Calvin Harris - I Need Your Love.ogg", 396.0));
        assert!(is_club_intl_hit_track("09_Balada_VIP", "Dancin (Krono Remix)", "Aaron Smith", "Aaron Smith - Dancin.ogg", 200.0));
        assert!(is_club_intl_hit_track("06_Baile_da_Rua", "FE!N", "Travis Scott", "Travis Scott - FE!N.ogg", 191.0));
        // Short placeholder WAVs (< 45s) excluded from Intl pool
        assert!(!is_club_intl_hit_track("09_Balada_VIP", "Vice Nightclub", "", "01_Vice_Nightclub_128BPM.wav", 10.0));

        // Brazilian funks -> Funk pool (not Intl)
        assert!(is_club_funk_track("06_Baile_da_Rua", "Fazer Falta", "MC Livinho", "MC Livinho - Fazer Falta.ogg"));
        assert!(is_club_funk_track("06_Baile_da_Rua", "Agora é Tudo Meu", "Dennis DJ", "Dennis DJ - Agora é Tudo Meu.ogg"));
        assert!(is_club_funk_track("06_Baile_da_Rua", "Sentadão", "Pedro Sampaio", "Pedro Sampaio - Sentadão.ogg"));
        assert!(is_club_funk_track("09_Balada_VIP", "Rave Dua Lipa", "DJ Topo", "DJ Topo - Rave Dua Lipa (Don't Start Now).ogg"));
        assert!(!is_club_intl_hit_track("09_Balada_VIP", "Rave Dua Lipa", "DJ Topo", "DJ Topo - Rave Dua Lipa (Don't Start Now).ogg", 180.0));
        assert!(is_club_funk_track("06_Baile_da_Rua", "São Paulo", "The Weeknd & Anitta", "The Weeknd & Anitta - São Paulo.ogg"));
        assert!(is_club_funk_track("06_Baile_da_Rua", "Montagem Xonada", "Montagem", "Montagem - Montagem Xonada.ogg"));

        // Slow rap stays out of both pools
        assert!(!is_club_funk_track("06_Baile_da_Rua", "Vida Loka Parte 2", "Racionais MCs", "Racionais MCs - Vida Loka Parte 2.ogg"));
        assert!(!is_club_intl_hit_track("06_Baile_da_Rua", "Vida Loka Parte 2", "Racionais MCs", "Racionais MCs - Vida Loka Parte 2.ogg", 351.0));
        assert!(!is_club_funk_track("06_Baile_da_Rua", "Calma na Alma", "ConeCrew Diretoria", "ConeCrew Diretoria - Calma na Alma.ogg"));
        assert!(!is_club_intl_hit_track("06_Baile_da_Rua", "Calma na Alma", "ConeCrew Diretoria", "ConeCrew Diretoria - Calma na Alma.ogg", 317.0));

        // Dance nightclub station filter excludes sertanejo / forro / friend stations
        assert!(is_dance_nightclub_station_id("09_Balada_VIP"));
        assert!(is_dance_nightclub_station_id("04_Afterhours"));
        assert!(is_dance_nightclub_station_id("06_Baile_da_Rua"));
        assert!(!is_dance_nightclub_station_id("10_Forro_e_Sertanejo"));
        assert!(!is_dance_nightclub_station_id("12_MPBrazil"));
        assert!(!is_dance_nightclub_station_id("16_Samba_e_Pagode"));
    }

    #[test]
    fn club_2x2_slot_pattern_alternates_two_intl_and_two_funks() {
        let mut engine_slot = 0u8;
        let mut rng = 0xCAFE_BABE_1234_5678u64;
        let intl_src = vec![(0usize, 0usize), (0, 1), (0, 2), (0, 3)];
        let funk_src = vec![(1usize, 0usize), (1, 1), (1, 2), (1, 3)];
        let mut intl_bag: Vec<(usize, usize)> = Vec::new();
        let mut funk_bag: Vec<(usize, usize)> = Vec::new();
        let mut last_pick: Option<(usize, usize)> = None;
        let mut seq = Vec::new();

        for _ in 0..8 {
            let want_funk = (engine_slot % 4) >= 2;
            if want_funk && funk_bag.is_empty() {
                funk_bag = funk_src.clone();
                shuffle_pairs_avoiding(&mut funk_bag, &mut rng, last_pick);
            } else if !want_funk && intl_bag.is_empty() {
                intl_bag = intl_src.clone();
                shuffle_pairs_avoiding(&mut intl_bag, &mut rng, last_pick);
            }
            let p = if want_funk { funk_bag.pop().unwrap() } else { intl_bag.pop().unwrap() };
            assert_ne!(last_pick, Some(p), "2x2 mixer must never repeat the same track immediately");
            seq.push(if p.0 == 1 { "funk" } else { "intl" });
            last_pick = Some(p);
            engine_slot = (engine_slot + 1) % 4;
        }
        assert_eq!(seq, vec!["intl", "intl", "funk", "funk", "intl", "intl", "funk", "funk"]);
    }

    #[test]
    fn club_troca_so_depois_do_auge_e_em_cima_da_batida() {
        let go = |at: f64, dur: f64, exit| should_start_club_crossfade((true, true), false, true, false, dur, at, at, exit);
        // Versao de 6 min, 2:20: so sai logo depois de um auge, nunca dentro dele.
        assert!(go(140.0, 360.0, (true, false, true)));
        assert!(!go(140.0, 360.0, (false, false, true)));
        assert!(!go(140.0, 360.0, (false, true, true)));
        // Fora do primeiro tempo do compasso espera.
        assert!(!go(140.0, 360.0, (true, false, false)));
        // Antes de 2:15 nunca corta.
        assert!(!go(130.0, 360.0, (true, false, true)));
        // Aos 2:42 (onde cortava sempre) segue tocando.
        assert!(!go(162.0, 360.0, (false, true, true)));
        // Musica comum de 3:20: faltando menos de 40 s, toca ate o fim e mixa no final.
        assert!(!go(165.0, 200.0, (true, false, true)));
        assert!(go(192.0, 200.0, (false, true, false)));
        // Muito longa: 3:45 fora do auge; 4:45 de qualquer jeito.
        assert!(go(226.0, 420.0, (false, false, true)));
        assert!(!go(226.0, 420.0, (false, true, true)));
        assert!(go(286.0, 420.0, (false, true, true)));
        // No carro nunca corta.
        assert!(!should_start_club_crossfade((false, false), false, true, false, 360.0, 182.0, 162.0, (true, false, true)));
    }

    #[test]
    fn speakers_play_whole_songs_and_podcasts_are_never_mixed() {
        let radio = StationMode::Radio;
        assert_eq!(auto_dj_rules_for(radio, true, true), (true, true));
        assert_eq!(auto_dj_rules_for(radio, true, false), (true, false));
        assert_eq!(auto_dj_rules_for(radio, false, true), (false, false));
        assert_eq!(auto_dj_rules_for(StationMode::Podcast, true, true), (false, false));
        // Caixinha aos 2:45 de uma musica de 6 min: segue tocando; so mixa perto do fim.
        let speaker = auto_dj_rules_for(radio, true, false);
        assert!(!should_start_club_crossfade(speaker, false, true, false, 360.0, 165.0, 165.0, (true, false, true)));
        assert!(should_start_club_crossfade(speaker, false, true, false, 360.0, 353.0, 353.0, (false, false, true)));
        // Episodio de 1 h na caixinha: antes pulava para o proximo aos 2:42.
        let pod = auto_dj_rules_for(StationMode::Podcast, true, false);
        assert!(!should_start_club_crossfade(pod, false, true, false, 3600.0, 200.0, 200.0, (true, false, true)));
    }

    #[test]
    fn funk_picked_from_another_station_keeps_its_own_theme() {
        let f = |st: &str| classify_club_video_cue(st, "Baile de Favela", "MC Joao", "MC Joao - Baile de Favela.mp3");
        // O tema vem da estacao dona da musica; pela Afterhours (no ar) o funk nao era reconhecido.
        assert_eq!(f("06_Baile_da_Rua"), 6);
        assert_eq!(f("04_Afterhours"), 0);
    }

    static LIVE_BEAT_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn club_dj_bass_swap_trades_sub_cleanly_and_terminates_outgoing() {
        let _live_beat_guard = LIVE_BEAT_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sr = 48_000u32;
        let frames = (sr as usize) * 3; // 3 seconds of 60 Hz sub-bass tone
        let make_sub = || -> Vec<f32> {
            let mut out = Vec::with_capacity(frames * 2);
            for i in 0..frames {
                let s = 0.45 * (std::f32::consts::TAU * 60.0 * (i as f32 / sr as f32)).sin();
                out.push(s);
                out.push(s);
            }
            out
        };

        // Incoming deck with 2.0s DJ mix-in: first 0.5s should have bass heavily attenuated
        let in_ctrl = Arc::new(SpatialControl::new());
        in_ctrl.set_full(0.0, 0.0, 1.0, 1, 0.0);
        in_ctrl.set_dj_mix_in(2.0);
        let in_out: Vec<f32> = SpatialSource::new(
            rodio::buffer::SamplesBuffer::new(2, sr, make_sub()),
            Arc::clone(&in_ctrl),
            0.0,
            180.0,
            true,
        )
        .collect();
        let early_in_rms = {
            let slice = &in_out[..sr as usize]; // first 0.5s stereo
            (slice.iter().map(|v| v * v).sum::<f32>() / slice.len() as f32).sqrt()
        };
        let late_in_rms = {
            let start = (sr as usize) * 4; // 2.0s..2.5s (mix-in complete)
            let slice = &in_out[start..start + sr as usize];
            (slice.iter().map(|v| v * v).sum::<f32>() / slice.len() as f32).sqrt()
        };
        assert!(
            early_in_rms < late_in_rms * 0.25,
            "incoming DJ mix-in should hold bass back initially (early={early_in_rms:.4}, late={late_in_rms:.4})"
        );

        // Outgoing deck with forced fade starting at 0.2s for 1.5s -> must terminate by ~1.7s
        let out_ctrl = Arc::new(SpatialControl::new());
        out_ctrl.set_full(0.0, 0.0, 1.0, 1, 0.0);
        out_ctrl.trigger_forced_fade_out(0.2, 1.5);
        let out_samples: Vec<f32> = SpatialSource::new(
            rodio::buffer::SamplesBuffer::new(2, sr, make_sub()),
            Arc::clone(&out_ctrl),
            0.0,
            180.0,
            true,
        )
        .collect();
        let out_frames = out_samples.len() / 2;
        assert!(
            out_frames < (sr as usize) * 2,
            "outgoing deck must stop cleanly after forced DJ fade-out (got {out_frames} frames)"
        );
    }

    #[test]
    fn small_speaker_mode_rolls_off_sub_bass_and_narrows_stereo() {
        let sr = 48_000usize;
        let frames = sr / 2;
        let sine_stereo = |freq: f32, left_only: bool| -> Vec<f32> {
            let mut out = Vec::with_capacity(frames * 2);
            for i in 0..frames {
                let s = 0.35 * (std::f32::consts::TAU * freq * (i as f32 / sr as f32)).sin();
                out.push(s);
                out.push(if left_only { 0.0 } else { s });
            }
            out
        };
        let render_rms = |data: Vec<f32>| -> (f32, f32) {
            let ctrl = Arc::new(SpatialControl::new());
            ctrl.set_full(0.0, 0.0, 1.0, 2, 0.0);
            let out: Vec<f32> =
                SpatialSource::new(VecStereoSource::new(data, sr as u32), ctrl, 0.0, 10.0, false)
                    .collect();
            let skip = (frames / 2) * 2;
            let mut sl = 0.0f64;
            let mut sr_sum = 0.0f64;
            let mut n = 0usize;
            for ch in out[skip..].chunks_exact(2) {
                sl += (ch[0] as f64) * (ch[0] as f64);
                sr_sum += (ch[1] as f64) * (ch[1] as f64);
                n += 1;
            }
            ((sl / n as f64).sqrt() as f32, (sr_sum / n as f64).sqrt() as f32)
        };

        let (sub_l, _) = render_rms(sine_stereo(50.0, false));
        let (mid_l, _) = render_rms(sine_stereo(1_500.0, false));
        assert!(
            sub_l < mid_l * 0.25,
            "expected strong 50Hz sub-bass roll-off vs 1.5kHz on small speaker (sub={sub_l:.4}, mid={mid_l:.4})"
        );

        let (pan_l, pan_r) = render_rms(sine_stereo(1_000.0, true));
        assert!(
            pan_r > pan_l * 0.45 && pan_l > pan_r,
            "expected hard-left source folded toward mono point source (L={pan_l:.4}, R={pan_r:.4})"
        );
    }

    #[test]
    fn club_pa_v2_mono_sub_air_and_wall_bleed() {
        let _live_beat_guard = LIVE_BEAT_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sr = 48_000u32;
        let frames = sr as usize / 2;

        let render = |freq: f32, left_only: bool, muffle: f32, reverb: f32| -> (f32, f32) {
            let ctrl = Arc::new(SpatialControl::new());
            ctrl.set_full(0.0, muffle, 1.0, 1, reverb);
            let mut data = Vec::with_capacity(frames * 2);
            for i in 0..frames {
                let s = (std::f32::consts::TAU * freq * i as f32 / sr as f32).sin() * 0.35;
                data.push(s);
                data.push(if left_only { 0.0 } else { s });
            }
            let mut src = SpatialSource::new(VecStereoSource::new(data, sr), ctrl, 0.0, 0.5, false);
            src.static_gain = true;
            let out: Vec<f32> = src.collect();
            let skip = out.len() / 2;
            let mut el = 0.0f64;
            let mut er = 0.0f64;
            let mut n = 0usize;
            for ch in out[skip..].chunks_exact(2) {
                el += (ch[0] as f64) * (ch[0] as f64);
                er += (ch[1] as f64) * (ch[1] as f64);
                n += 1;
            }
            ((el / n as f64).sqrt() as f32, (er / n as f64).sqrt() as f32)
        };

        // (a) Mono-coherent sub array: hard-left 55 Hz tone bleeds strong in-phase bass to right ear
        let (sub_l, sub_r) = render(55.0, true, 0.0, 0.0);
        assert!(
            sub_r > 0.03 && sub_l > sub_r,
            "expected mono-coherent sub bleed on R (L={sub_l:.4}, R={sub_r:.4})"
        );

        // (b) Line-array air presence on dancefloor vs heavily attenuated behind concrete wall
        let (hi_floor, _) = render(8_000.0, false, 0.0, 0.0);
        let (hi_wall, _) = render(8_000.0, false, 0.7, 0.0);
        assert!(
            hi_floor > hi_wall * 4.0,
            "expected crisp 8 kHz air on floor vs wall (floor={hi_floor:.4}, wall={hi_wall:.4})"
        );

        // (c) Concrete wall mono sub bleed stays strong with muffle = 0.7
        let (wall_sub_l, wall_sub_r) = render(55.0, true, 0.7, 0.0);
        assert!(
            wall_sub_r > wall_sub_l * 0.18 && wall_sub_r > 0.04 && wall_sub_l > 0.05,
            "expected strong mono sub bleed through wall (L={wall_sub_l:.4}, R={wall_sub_r:.4})"
        );
    }

    #[test]
    fn club_pa_live_beat_detector_spikes_on_bass_kicks() {
        let _live_beat_guard = LIVE_BEAT_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_live_beat();
        let sr = 48_000u32;
        let frames = sr as usize; // 1.0s with repeating 60 Hz kick bursts
        let mut data = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let phase = i % (sr as usize / 2); // 120 BPM kick every 0.5s
            let env = if phase < 6_000 { 0.85 * (1.0 - phase as f32 / 6_000.0) } else { 0.0 };
            let s = (std::f32::consts::TAU * 60.0 * i as f32 / sr as f32).sin() * env;
            data.push(s);
            data.push(s);
        }
        let ctrl = Arc::new(SpatialControl::new());
        ctrl.set_full(0.0, 0.0, 1.0, 1, 0.0);
        let mut src = SpatialSource::new(VecStereoSource::new(data, sr), ctrl, 0.0, 1.0, false);
        src.static_gain = true;
        let mut peak_bass = 0.0f32;
        let mut peak_beat = 0.0f32;
        for (idx, _sample) in src.by_ref().enumerate() {
            if idx % 1024 == 0 {
                let (b, _a, k) = latest_live_beat();
                peak_bass = peak_bass.max(b);
                peak_beat = peak_beat.max(k);
            }
        }
        assert!(
            peak_bass > 0.15 && peak_beat > 0.25,
            "expected live club beat spike on 60Hz kicks (bass={peak_bass:.3}, beat={peak_beat:.3})"
        );
        drop(src);
        assert_eq!(latest_live_beat(), (0.0, 0.0, 0.0));
    }

    /// Uma batida de 120 BPM vira uma pancada por batida; musica sem bumbo e escuta desligada, nenhuma.
    #[test]
    fn kick_counter_follows_the_bass_you_hear() {
        let _guard = LIVE_BEAT_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sr = 48_000u32;
        let run = |gain: f32, mode: u8, muffle: f32, music: bool, vol: f32| {
            let secs = 6usize;
            let mut data = Vec::new();
            let mut seed = 7u32;
            for i in 0..sr as usize * secs {
                let t = i as f32 / sr as f32;
                let phase = (i % (sr as usize / 2)) as f32 / sr as f32;
                let kick = if music { (std::f32::consts::TAU * 58.0 * t).sin() * (-phase * 11.0).exp() * 0.75 } else { 0.0 };
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let hiss = (seed >> 16) as f32 / 65_536.0 - 0.5;
                let s = (kick + (std::f32::consts::TAU * 440.0 * t).sin() * 0.12 + hiss * 0.05) * vol;
                data.extend([s, s]);
            }
            let ctrl = Arc::new(SpatialControl::new());
            ctrl.set_full(0.0, muffle, gain, mode, 0.0);
            let mut src = SpatialSource::new(VecStereoSource::new(data, sr), ctrl, 0.0, 60.0, false)
                .with_sidechain(Arc::new(SpatialControl::new()));
            src.static_gain = true;
            let before = latest_kick().0;
            src.for_each(drop);
            let (n, force) = latest_kick();
            (n.wrapping_sub(before) & 0xFF_FFFF, force)
        };
        FEEL_ON.store(false, Ordering::Relaxed);
        assert_eq!(run(1.0, 1, 0.0, true, 1.0).0, 0, "desligada e contou");
        FEEL_ON.store(true, Ordering::Relaxed);
        for (mode, muffle) in [(1u8, 0.0f32), (1, 0.6), (0, 0.0), (0, 0.4)] {
            let (n, near) = run(1.0, mode, muffle, true, 1.0);
            assert!((10..=13).contains(&n), "modo {mode} abafado {muffle}: {n} pancadas em 12 batidas");
            let (_, far) = run(0.35, mode, muffle, true, 1.0);
            assert!(near > 0.12 && far < near * 0.8, "modo {mode}: perto {near} longe {far}");
        }
        assert_eq!(run(0.02, 1, 0.0, true, 1.0).0, 0, "quase sem som e ainda tremeu");
        assert!(run(1.0, 1, 0.0, false, 1.0).0 <= 1, "sem bumbo e tremeu");
        FEEL_ON.store(false, Ordering::Relaxed);
    }

    /// O som do lugar aparece na maioria dos carros, e o resto continua variado.
    #[test]
    fn neighbor_cars_play_the_sound_of_the_place() {
        let tmp = std::env::temp_dir().join(format!("vw_regiao_{}", std::process::id()));
        for st in ["04_Afterhours", "06_Baile_da_Rua", "10_Forro_e_Sertanejo", "13_Anime", "14_Leonida_305", "18_Sinfonia_do_Abismo"] {
            let d = tmp.join(st);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("station.ini"), "name = X\nmode = radio\n").unwrap();
            std::fs::write(d.join("A - B.wav"), b"x").unwrap();
        }
        let mut e = EngineState::new(tmp.clone(), tmp.clone());
        assert!(e.stations.len() >= 6);
        let mut share = |at: Option<(f32, f32)>, id: &str| {
            e.neighbor_at = at;
            let mut hits = 0;
            for i in 0..2000 {
                let (si, _) = e.neighbor_pick(&format!("{at:?}{i}")).unwrap();
                hits += usize::from(e.stations[si].id == id);
            }
            hits as f32 / 2000.0
        };
        assert!(share(Some((-3870.0, 4975.0)), "10_Forro_e_Sertanejo") > 0.6);
        assert!(share(Some((-1700.0, -2500.0)), "06_Baile_da_Rua") > 0.6);
        assert!(share(Some((-1700.0, 500.0)), "14_Leonida_305") > 0.45);
        let any = share(None, "13_Anime");
        assert!((0.10..0.24).contains(&any), "{any}");
        let rare = share(Some((-3870.0, 4975.0)), "13_Anime");
        assert!((0.01..0.12).contains(&rare), "sumiu a variedade: {rare}");
        // O mesmo carro nao troca de musica quando muda de bairro.
        e.neighbor_at = Some((-3870.0, 4975.0));
        let a = e.neighbor_pick("fusca");
        e.neighbor_at = Some((1400.0, 600.0));
        assert_eq!(a, e.neighbor_pick("fusca"));
        // O carro que o jogador dirigiu fica na radio que ele deixou, em qualquer bairro.
        for id in ["13_Anime", "04_Afterhours"] {
            e.neighbor_fix("meu", Some(id));
            let (si, _) = e.neighbor_pick("meu").unwrap();
            assert_eq!(e.stations[si].id, id);
        }
        e.neighbor_fix("fusca", Some("nao existe"));
        assert_eq!(a, e.neighbor_pick("fusca"));
        // Da rua so sai radio que esta na roda.
        e.wheel_slots = vec!["13_Anime".into(), "04_Afterhours".into()];
        e.neighbor_memory.clear();
        for i in 0..300 {
            let (si, _) = e.neighbor_pick(&format!("roda{i}")).unwrap();
            assert!(["13_Anime", "04_Afterhours"].contains(&e.stations[si].id.as_str()));
        }
        // A radio no ar e uma so: quem ouve da rua e quem entra pega a mesma musica no mesmo ponto.
        let si = e.stations.iter().position(|s| s.id == "13_Anime").unwrap();
        let (t1, p1) = e.advance_radio_clock(si).unwrap();
        let (t2, p2) = e.advance_radio_clock(si).unwrap();
        assert!(t1 == t2 && (p2 - p1).abs() < 0.5);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn new_commands_from_the_script_are_understood() {
        let c: PlayerCmd = serde_json::from_str(r#"{"action":"neighbor_play","key":"a1","x":-100.5,"y":20}"#).unwrap();
        assert!(matches!(c, PlayerCmd::NeighborPlay { x: Some(x), y: Some(y), .. } if x == -100.5 && y == 20.0));
        let c: PlayerCmd = serde_json::from_str(r#"{"action":"neighbor_play","key":"a1"}"#).unwrap();
        assert!(matches!(c, PlayerCmd::NeighborPlay { x: None, .. }));
        let c: PlayerCmd = serde_json::from_str(r#"{"action":"feel","on":true}"#).unwrap();
        assert!(matches!(c, PlayerCmd::Feel { on: true }));
        let c: PlayerCmd = serde_json::from_str(r#"{"action":"weather_talk","topic":"perto_chuva","secs":90}"#).unwrap();
        assert!(matches!(c, PlayerCmd::WeatherTalk { ref topic, secs } if topic == "perto_chuva" && secs == 90.0));
    }

    #[test]
    fn lua_empty_map_deserializes_as_empty_vec_for_wheel_and_ui_cmds() {
        let cmd_w: PlayerCmd =
            serde_json::from_str(r#"{"action":"set_wheel_meta","hashes":{}}"#).unwrap();
        assert!(matches!(cmd_w, PlayerCmd::SetWheelMeta { hashes: Some(h), .. } if h.is_empty()));

        let cmd_u: PlayerCmd =
            serde_json::from_str(r#"{"action":"set_ui_state","wheel_slots":{}}"#).unwrap();
        assert!(matches!(cmd_u, PlayerCmd::SetUiState { wheel_slots: Some(s), .. } if s.is_empty()));

        let cmd_a: PlayerCmd =
            serde_json::from_str(r#"{"action":"set_wheel_meta","hashes":[123,456]}"#).unwrap();
        assert!(matches!(cmd_a, PlayerCmd::SetWheelMeta { hashes: Some(h), .. } if h == vec![123, 456]));

        let cmd_m: PlayerCmd = serde_json::from_str(r#"{"action":"set_wheel_meta"}"#).unwrap();
        assert!(matches!(cmd_m, PlayerCmd::SetWheelMeta { hashes: None, pic_binds: None, .. }));

        let cmd_pb: PlayerCmd =
            serde_json::from_str(r#"{"action":"set_wheel_meta","pic_binds":["0x1=0x2","0x3=0x4"]}"#)
                .unwrap();
        assert!(matches!(
            cmd_pb,
            PlayerCmd::SetWheelMeta { pic_binds: Some(pb), .. } if pb == vec!["0x1=0x2", "0x3=0x4"]
        ));

        let cmd_pbe: PlayerCmd =
            serde_json::from_str(r#"{"action":"set_wheel_meta","pic_binds":{}}"#).unwrap();
        assert!(matches!(
            cmd_pbe,
            PlayerCmd::SetWheelMeta { pic_binds: Some(pb), .. } if pb.is_empty()
        ));
    }

    /// Troca de repertorio na pista: a radio nova assume pela mixagem, com a musica do comeco. Antes
    /// passava por `select_station_inner`, que derrubava a que estava saindo e entrava pela metade.
    #[test]
    fn troca_de_repertorio_na_pista_nao_corta() {
        let tmp = std::env::temp_dir().join(format!("vw_troca_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        for st in ["06_Baile_da_Rua", "05_Brasilidades_FM"] {
            let d = tmp.join(st);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("station.ini"), "name = X\nmode = radio\nshuffle = true\n").unwrap();
            for i in 0..6 {
                std::fs::write(d.join(format!("A{i} - M{i}.wav")), b"x").unwrap();
            }
        }
        let mut engine = EngineState::new(tmp.clone(), tmp.clone());
        let at = |e: &EngineState, id: &str| e.stations.iter().position(|s| s.id == id).unwrap();
        let (old, new) = (at(&engine, "06_Baile_da_Rua"), at(&engine, "05_Brasilidades_FM"));
        engine.active_station_idx = Some(old);
        engine.pending_next_station = Some("05_Brasilidades_FM".into());
        let before = Arc::as_ptr(&engine.spatial);
        engine.start_club_crossfade();
        assert_eq!(engine.active_station_idx, Some(new));
        assert!(engine.pending_next_station.is_none());
        assert_eq!(Arc::as_ptr(&engine.outgoing_spatial), before, "a que sai continua no canal dela");
        let clock = engine.radio_clocks[new].as_ref().unwrap();
        assert!(clock.track_started_at.elapsed().as_secs() < 2, "a nova comeca do inicio");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Trocar de estacao nao espera o disco: anota na memoria e grava depois, com a posicao da antiga.
    #[test]
    fn posicao_e_gravada_depois_do_som_e_nunca_se_perde() {
        let tmp = std::env::temp_dir().join(format!("vw_test_grava_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for d in ["01_A", "02_B"] {
            let d = tmp.join(d);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("station.ini"), "name = X\nmode = podcast\n").unwrap();
            for i in 0..6 {
                std::fs::write(d.join(format!("A{i} - M{i}.wav")), b"x").unwrap();
            }
        }
        let mut engine = EngineState::new(tmp.clone(), tmp.clone());
        engine.stations.retain(|s| s.id == "01_A" || s.id == "02_B");
        let file = tmp.join(".vicewaves_state.json");
        let _ = std::fs::remove_file(&file);
        engine.active_station_idx = engine.stations.iter().position(|s| s.id == "01_A");
        engine.track_index = 4;
        engine.save_current_progress();
        assert!(!file.exists(), "gravou no disco antes da musica");
        engine.active_station_idx = engine.stations.iter().position(|s| s.id == "02_B");
        engine.track_index = 1;
        engine.flush_persisted_state(false);
        let saved = crate::stations::load_persisted_state(&tmp);
        assert_eq!(saved.progress["01_A"].track_index, 4);
        assert_eq!(saved.last_station.as_deref(), Some("02_B"));
        let _ = std::fs::remove_file(&file);
        engine.flush_persisted_state(false);
        assert!(!file.exists(), "ficou gravando sem parar");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn vm_suspend_pauses_and_resumes_clock_cleanly() {
        let tmp = std::env::temp_dir().join("vw_test_vm_suspend");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let mut engine = EngineState::new(tmp.clone(), tmp.clone());
        engine.active_station_idx = Some(0);
        engine.radio_clocks.clear();
        engine.radio_clocks.push(Some(RadioClock {
            order: vec![0],
            cursor: 0,
            track_started_at: Instant::now() - Duration::from_secs(12),
            paused_elapsed: None,
        }));
        assert!(!engine.is_effectively_paused());

        engine.sync_vm_suspend(true);
        assert!(engine.is_effectively_paused());
        assert!(engine.radio_clocks[0].as_ref().unwrap().paused_elapsed.is_some());

        // Calling resume while auto_paused stays effectively paused, while clearing clock freeze
        engine.auto_paused = true;
        engine.sync_vm_suspend(false);
        assert!(engine.is_effectively_paused());
        assert!(engine.radio_clocks[0].as_ref().unwrap().paused_elapsed.is_none());

        engine.auto_paused = false;
        assert!(!engine.is_effectively_paused());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn menu_music_keeps_radio_playing_softly_when_vm_suspends() {
        let tmp = std::env::temp_dir().join("vw_test_menu_music");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let mut engine = EngineState::new(tmp.clone(), tmp.clone());
        engine.active_station_idx = Some(0);
        engine.radio_clocks.clear();
        engine.radio_clocks.push(Some(RadioClock {
            order: vec![0],
            cursor: 0,
            track_started_at: Instant::now() - Duration::from_secs(5),
            paused_elapsed: None,
        }));

        // Default off: VM suspend pauses playback
        engine.sync_vm_suspend(true);
        assert!(engine.is_effectively_paused());
        assert!(!engine.menu_duck_active);

        // Enable menu music while suspended: resumes smoothly with soft duck
        engine.apply_cmd(PlayerCmd::SetMenuMusic { enabled: true });
        assert!(!engine.is_effectively_paused());
        assert!(engine.menu_duck_active);

        // Exiting pause map clears duck
        engine.sync_vm_suspend(false);
        assert!(!engine.is_effectively_paused());
        assert!(!engine.menu_duck_active);

        // Re-entering pause map with menu music ON stays playing & ducks softly
        engine.sync_vm_suspend(true);
        assert!(!engine.is_effectively_paused());
        assert!(engine.menu_duck_active);
        assert!(engine.radio_clocks[0].as_ref().unwrap().paused_elapsed.is_none());

        // Turning menu music OFF while suspended pauses cleanly
        engine.apply_cmd(PlayerCmd::SetMenuMusic { enabled: false });
        assert!(engine.is_effectively_paused());
        assert!(!engine.menu_duck_active);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn vocal_pocket_carves_speech_mids_and_pause_swell_breathes() {
        let sr = 48_000u32;
        let run_rms = |freq_hz: f32, vp: f32, voice_env: f32| -> f32 {
            let frames = sr as usize; // 1.0s settle + measure tail
            let mut data = Vec::with_capacity(frames * 2);
            for i in 0..frames {
                let s = (core::f32::consts::TAU * freq_hz * i as f32 / sr as f32).sin() * 0.4;
                data.push(s);
                data.push(s);
            }
            let ctrl = Arc::new(SpatialControl::new());
            ctrl.set_full(0.0, 0.0, 1.0, 0, 0.0);
            ctrl.set_vocal_pocket(vp);
            let sc = Arc::new(SpatialControl::new());
            sc.set_voice_env(voice_env);
            let src = SpatialSource::new(VecStereoSource::new(data, sr), ctrl, 0.0, 5.0, false)
                .with_static_gain(Some(1.0))
                .with_sidechain(sc);
            let out: Vec<f32> = src.collect();
            let skip = (frames / 2) * 2;
            let mut sum = 0.0f64;
            let mut n = 0usize;
            for ch in out[skip..].chunks_exact(2) {
                sum += (ch[0] as f64) * (ch[0] as f64);
                n += 1;
            }
            (sum / n as f64).sqrt() as f32
        };

        let mid_dry = run_rms(1_800.0, 0.0, 0.0);
        let mid_vp = run_rms(1_800.0, 1.0, 1.0);
        assert!(
            mid_vp < mid_dry * 0.72,
            "expected vocal pocket dip at 1800 Hz (dry={mid_dry:.4}, vp={mid_vp:.4})"
        );

        let bass_dry = run_rms(80.0, 0.0, 0.0);
        let bass_vp = run_rms(80.0, 1.0, 1.0);
        assert!(
            bass_vp > bass_dry * 0.90,
            "expected bass intact at 80 Hz during vocal pocket (dry={bass_dry:.4}, vp={bass_vp:.4})"
        );

        let speaking = run_rms(1_800.0, 1.0, 1.0);
        let pause = run_rms(1_800.0, 1.0, 0.0);
        assert!(
            pause > speaking * 1.45,
            "expected music swell during radialista pause (speaking={speaking:.4}, pause={pause:.4})"
        );
    }

    #[test]
    fn station_dj_isolation_blocks_smart_pool_on_friend_and_dedicated_stations() {
        let tmp = std::env::temp_dir().join("vw_test_dj_iso");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("custom_excl").join("vinhetas")).unwrap();
        std::fs::write(tmp.join("custom_excl").join("vinhetas").join(".exclusive"), b"").unwrap();

        let mk_st = |id: &str, mode: StationMode, n_vin: usize| Station {
            id: id.into(),
            name: id.into(),
            subtitle: String::new(),
            badge: String::new(),
            category: String::new(),
            club: false,
            wheel: None,
            mode,
            accent: "#ffffff".into(),
            shuffle: true,
            vinheta_every: 2,
            cover_path: None,
            cover_slot: None,
            is_live: false,
            stream_url: None,
            fallback_urls: Vec::new(),
            radio_browser_uuid: None,
            tracks: Vec::new(),
            vinhetas: (0..n_vin)
                .map(|i| VinhetaClip {
                    track: TrackInfo {
                        path: tmp.join(format!("v{i}.ogg")),
                        title: format!("V{i}"),
                        artist: String::new(),
                        duration_secs: 5.0,
                        is_hit: false,
                    },
                    contexts: vec![VinhetaContext::General],
                    target_track_query: None,
                })
                .collect(),
        };

        assert!(station_isolates_dj_cast(&tmp, &mk_st("12_MPBrazil", StationMode::Radio, 0)));
        assert!(station_isolates_dj_cast(&tmp, &mk_st("16_Samba_e_Pagode", StationMode::Radio, 0)));
        assert!(station_isolates_dj_cast(&tmp, &mk_st("18_Sinfonia_do_Abismo", StationMode::Radio, 0)));
        assert!(station_isolates_dj_cast(&tmp, &mk_st("07_Modo_Foco", StationMode::Radio, 0)));
        assert!(station_isolates_dj_cast(&tmp, &mk_st("pod_x", StationMode::Podcast, 0)));
        assert!(station_isolates_dj_cast(&tmp, &mk_st("custom_excl", StationMode::Radio, 0)));
        assert!(station_isolates_dj_cast(&tmp, &mk_st("curated_cast", StationMode::Radio, 8)));
        assert!(!station_isolates_dj_cast(&tmp, &mk_st("01_CDR_2000", StationMode::Radio, 5)));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn room_reverb_produces_short_finite_decay() {
        let mut rev = RoomReverb::new(48_000);
        let (l0, r0) = rev.process(1.0, 1.0);
        assert!(l0.is_finite() && r0.is_finite());

        let mut early = 0.0f32;
        let mut late = 0.0f32;
        for i in 0..24_000 {
            let (wl, wr) = rev.process(0.0, 0.0);
            assert!(wl.is_finite() && wr.is_finite());
            let e = wl * wl + wr * wr;
            if (200..6_000).contains(&i) {
                early += e;
            } else if i >= 18_000 {
                late += e;
            }
        }
        assert!(early > 1e-4, "expected audible short room tail, got {early}");
        assert!(late < early * 0.15, "expected RoomReverb to decay faster than ClubReverb (early={early}, late={late})");
    }

    #[test]
    fn venue_ambient_mode_keeps_warm_body_and_room_reverb_distinct_from_small_speaker() {
        let sr = 48_000u32;
        let mut pcm = Vec::with_capacity(sr as usize * 2);
        for i in 0..sr {
            let t = i as f32 / sr as f32;
            let s = 0.35 * (std::f32::consts::TAU * 130.0 * t).sin()
                + 0.20 * (std::f32::consts::TAU * 1_200.0 * t).sin();
            pcm.push(s);
            pcm.push(s * 0.75);
        }

        let run = |mode: u8, reverb: f32| -> (f32, f32) {
            let ctrl = Arc::new(SpatialControl::new());
            ctrl.set_full(0.0, 0.0, 1.0, mode, reverb);
            let out: Vec<f32> = SpatialSource::new(
                VecStereoSource::new(pcm.clone(), sr),
                ctrl,
                0.0,
                1.0,
                false,
            )
            .with_static_gain(Some(1.0))
            .collect();
            let mut l_e = 0.0f32;
            let mut diff_e = 0.0f32;
            for chunk in out.chunks_exact(2).skip(sr as usize / 2) {
                l_e += chunk[0] * chunk[0];
                let d = chunk[0] - chunk[1];
                diff_e += d * d;
            }
            (l_e, diff_e)
        };

        let (small_e, small_diff) = run(2, 0.0);
        let (venue_e, venue_diff) = run(3, 0.24);
        assert!(
            venue_e > small_e * 1.15,
            "expected VenueAmbient to retain warmer body than SmallSpeaker (venue={venue_e}, small={small_e})"
        );
        assert!(
            venue_diff > small_diff * 1.20,
            "expected VenueAmbient to preserve wider room stereo than SmallSpeaker (venue={venue_diff}, small={small_diff})"
        );
        assert!(!allow_vinhetas_for_mode(false, 2));
        assert!(!allow_vinhetas_for_mode(false, 3));
        assert!(!allow_vinhetas_for_mode(false, 4));
    }

    #[test]
    fn outdoor_pa_and_headphones_modes_match_target_contours() {
        let sr = 48_000u32;
        let mut pcm = Vec::with_capacity(sr as usize * 2);
        for i in 0..sr {
            let t = i as f32 / sr as f32;
            let s = 0.45 * (std::f32::consts::TAU * 50.0 * t).sin();
            pcm.push(s);
            pcm.push(s);
        }
        let rms = |mode: u8| -> f32 {
            let ctrl = Arc::new(SpatialControl::new());
            ctrl.set_full(0.0, 0.0, 1.0, mode, 0.0);
            let out: Vec<f32> = SpatialSource::new(
                VecStereoSource::new(pcm.clone(), sr),
                ctrl,
                0.0,
                1.0,
                false,
            )
            .with_static_gain(Some(1.0))
            .collect();
            let sum: f32 = out.iter().skip(sr as usize).map(|v| v * v).sum();
            (sum / (sr as f32)).sqrt()
        };

        let hp = rms(5);
        let out_pa = rms(4);
        let small = rms(2);
        assert!(
            hp > out_pa * 1.6,
            "Headphones should keep deep 50 Hz bass far fuller than OutdoorPA (hp={hp}, pa={out_pa})"
        );
        assert!(
            out_pa > small * 1.2,
            "OutdoorPA should carry fuller low end than SmallSpeaker (pa={out_pa}, small={small})"
        );
        assert!(allow_vinhetas_for_mode(false, 0));
        assert!(allow_vinhetas_for_mode(false, 5));
    }

    #[test]
    fn native_rage_filter_cutoffs_shape_venue_output() {
        let sr = 48_000u32;
        let mut pcm = Vec::with_capacity(sr as usize * 2);
        for i in 0..sr {
            let t = i as f32 / sr as f32;
            let s = 0.40 * (std::f32::consts::TAU * 4_500.0 * t).sin();
            pcm.push(s);
            pcm.push(s);
        }
        let rms_with_lpf = |lpf_hz: u32| -> f32 {
            let ctrl = Arc::new(SpatialControl::new());
            ctrl.set_full(0.0, 0.0, 1.0, 3, 0.0);
            ctrl.set_native_filters(lpf_hz, 100);
            let out: Vec<f32> = SpatialSource::new(
                VecStereoSource::new(pcm.clone(), sr),
                ctrl,
                0.0,
                1.0,
                false,
            )
            .with_static_gain(Some(1.0))
            .collect();
            let sum: f32 = out.iter().skip(sr as usize).map(|v| v * v).sum();
            (sum / (sr as f32)).sqrt()
        };

        let bright = rms_with_lpf(11_000);
        let muffled = rms_with_lpf(900);
        assert!(
            muffled < bright * 0.40,
            "Live RAGE LPF cutoff should clearly attenuate highs (bright={bright}, muffled={muffled})"
        );
    }

    #[test]
    fn peaking_biquad_boosts_and_cuts_target_band() {
        let sr = 48_000u32;
        let run = |gain_db: f32| -> f32 {
            let mut b = Biquad::peaking(sr, 1_000.0, 1.5, gain_db);
            let mut sum = 0.0f32;
            for i in 0..sr {
                let x = 0.25 * (std::f32::consts::TAU * 1_000.0 * (i as f32 / sr as f32)).sin();
                let y = b.tick(x);
                if i >= sr / 2 {
                    sum += y * y;
                }
            }
            (sum / (sr as f32 / 2.0)).sqrt()
        };
        let flat = run(0.0);
        let boost = run(6.0);
        let cut = run(-6.0);
        assert!(boost > flat * 1.85, "expected +6 dB boost (flat={flat}, boost={boost})");
        assert!(cut < flat * 0.56, "expected -6 dB cut (flat={flat}, cut={cut})");
    }

    #[test]
    fn fm_static_injects_bandpass_noise_and_respects_club_bypass() {
        let sr = 48_000u32;
        let silence = vec![0.0f32; (sr as usize) * 2];
        let noise_rms = |mode: u8, fm_level: f32| -> f32 {
            let ctrl = Arc::new(SpatialControl::new());
            ctrl.set_full(0.0, 0.0, 1.0, mode, 0.0);
            ctrl.set_fm_static(fm_level);
            let out: Vec<f32> = SpatialSource::new(
                VecStereoSource::new(silence.clone(), sr),
                ctrl,
                0.0,
                1.0,
                false,
            )
            .with_static_gain(Some(1.0))
            .collect();
            let sum: f32 = out.iter().skip(sr as usize).map(|v| v * v).sum();
            (sum / (sr as f32)).sqrt()
        };

        let car_dry = noise_rms(0, 0.0);
        let car_tunnel = noise_rms(0, 0.55);
        let club_tunnel = noise_rms(1, 0.55);
        assert!(car_dry < 1e-6, "expected silence with fm_static=0, got {car_dry}");
        assert!(car_tunnel > 0.002, "expected audible FM static in tunnel, got {car_tunnel}");
        assert!(club_tunnel < 1e-6, "ClubPA mode must bypass FM tunnel static, got {club_tunnel}");
    }

    /// O defeito antigo: bater o carro calava a musica por 30, 40 segundos. Aqui o carro bate de todo
    /// jeito (uma vez, em rajada, sem parar, na troca de musica) e a musica nunca some, nunca fica
    /// presa no chiado e volta identica a que tocaria sem batida nenhuma.
    #[test]
    fn batida_chia_e_a_musica_nunca_para() {
        let sr = 48_000usize;
        let secs = 12usize;
        let music: Vec<f32> = (0..sr * secs)
            .flat_map(|i| {
                let t = i as f32 / sr as f32;
                let v = 0.22 * (t * 110.0 * std::f32::consts::TAU).sin() + 0.10 * (t * 440.0 * std::f32::consts::TAU).sin();
                [v, v * 0.9]
            })
            .collect();
        let run = |mode: u8, hits: &dyn Fn(usize) -> Option<f32>| -> Vec<f32> {
            let ctrl = Arc::new(SpatialControl::new());
            ctrl.set_full(0.0, 0.0, 1.0, mode, 0.0);
            ctrl.crash(1.0); // batida antiga, antes desta musica entrar: nao pode chiar
            let mut src =
                SpatialSource::new(VecStereoSource::new(music.clone(), sr as u32), ctrl.clone(), 0.0, secs as f64, false)
                    .with_static_gain(Some(1.0));
            let mut out = Vec::with_capacity(music.len());
            for frame in 0..sr * secs {
                if let Some(f) = hits(frame) {
                    ctrl.crash(f);
                }
                out.push(src.next().expect("a musica acabou antes da hora"));
                out.push(src.next().expect("a musica acabou antes da hora"));
            }
            out
        };
        let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
        let dry = run(0, &|_| None);
        let win = sr / 10 * 2; // janelas de 0,1 s
        let check = |out: &[f32], from: usize, nome: &str| {
            assert!(out.iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{nome}: som invalido");
            for k in from..(secs * 10 - 5) {
                let (a, b) = (rms(&out[k * win..(k + 1) * win]), rms(&dry[k * win..(k + 1) * win]));
                assert!(a >= b * 0.55, "{nome}: a musica sumiu em {:.1}s ({a} de {b})", k as f32 / 10.0);
                assert!(a <= b * 1.9, "{nome}: estourou em {:.1}s ({a} de {b})", k as f32 / 10.0);
            }
        };
        // Uma batida forte aos 3 s: muda o som na hora e em 1 s volta a ser exatamente a musica.
        let one = run(0, &|f| (f == 3 * sr).then_some(1.0));
        check(&one, 5, "uma batida");
        let diff = |a: &[f32], from: f32, to: f32| {
            let (i, j) = ((from * sr as f32) as usize * 2, (to * sr as f32) as usize * 2);
            rms(&a[i..j].iter().zip(&dry[i..j]).map(|(x, y)| x - y).collect::<Vec<_>>())
        };
        assert!(diff(&one, 0.0, 3.0) < 1e-6, "chiou sem bater");
        assert!(diff(&one, 3.02, 3.4) > 0.012, "nao da para ouvir a batida: {}", diff(&one, 3.02, 3.4));
        assert!(diff(&one, 4.1, 11.9) < 1e-5, "o chiado ficou preso: {}", diff(&one, 4.1, 11.9));
        // Batida leve dura menos.
        let soft = run(0, &|f| (f == 3 * sr).then_some(0.1));
        assert!(diff(&soft, 3.5, 11.9) < 1e-5);
        // Raspando na parede: 40 batidas por segundo durante 5 s.
        let many = run(0, &|f| ((2 * sr..7 * sr).contains(&f) && f % (sr / 40) == 0).then_some(1.0));
        check(&many, 5, "raspando");
        assert!(diff(&many, 8.1, 11.9) < 1e-5, "ficou chiando depois de parar de bater");
        // Fora do carro (boate, caixinha, fone) a batida nao faz nada.
        for mode in [1u8, 2, 3, 4, 5] {
            let calm = run(mode, &|_| None);
            let hit = run(mode, &|f| (f % sr == 0).then_some(1.0));
            assert!(calm == hit, "modo {mode} chiou");
        }
    }

    /// Raio, carro amassado e vento: nunca calam a musica, nunca estouram, so valem no carro e, ao
    /// acabar, o som volta a ser exatamente o de antes.
    #[test]
    fn raio_lataria_e_vento_nao_estragam_a_musica() {
        let sr = 48_000usize;
        let secs = 14usize;
        let music: Vec<f32> = (0..sr * secs)
            .flat_map(|i| {
                let t = i as f32 / sr as f32;
                let s = |hz: f32| (t * hz * std::f32::consts::TAU).sin();
                let v = 0.22 * s(70.0) + 0.10 * s(440.0) + 0.05 * s(6_000.0);
                [v, v * 0.9]
            })
            .collect();
        let run = |mode: u8, ev: &dyn Fn(usize, &SpatialControl)| -> Vec<f32> {
            let ctrl = Arc::new(SpatialControl::new());
            ctrl.set_full(0.0, 0.0, 1.0, mode, 0.0);
            ctrl.zap(1.0); // raio de antes desta musica
            let mut src =
                SpatialSource::new(VecStereoSource::new(music.clone(), sr as u32), ctrl.clone(), 0.0, secs as f64, false)
                    .with_static_gain(Some(1.0));
            let mut out = Vec::with_capacity(music.len());
            for frame in 0..sr * secs {
                ev(frame, &ctrl);
                out.push(src.next().expect("a musica acabou antes da hora"));
                out.push(src.next().expect("a musica acabou antes da hora"));
            }
            out
        };
        let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
        let dry = run(0, &|_, _| ());
        let span = |a: f32, b: f32| (a * sr as f32) as usize * 2..(b * sr as f32) as usize * 2;
        let diff = |x: &[f32], a: f32, b: f32| {
            rms(&x[span(a, b)].iter().zip(&dry[span(a, b)]).map(|(p, q)| p - q).collect::<Vec<_>>())
        };
        let check = |x: &[f32], nome: &str| {
            assert!(x.iter().all(|v| v.is_finite() && v.abs() <= 1.0), "{nome}: som invalido");
            for k in 5..(secs * 10 - 5) {
                let w = span(k as f32 / 10.0, (k + 1) as f32 / 10.0);
                let (a, b) = (rms(&x[w.clone()]), rms(&dry[w]));
                assert!(a > b * 0.6 && a < b * 1.5, "{nome}: volume {a} de {b} em {k}");
            }
            // Sem estalo de emenda: nenhum salto maior que o da propria musica com folga.
        };
        let zap = run(0, &|f, c| if f == 4 * sr { c.zap(1.0) });
        check(&zap, "raio");
        assert!(diff(&zap, 0.0, 4.0) < 1e-6, "estalou sem raio");
        assert!(diff(&zap, 4.0, 4.4) > 0.008, "raio nao se ouve: {}", diff(&zap, 4.0, 4.4));
        assert!(diff(&zap, 5.0, 13.9) < 1e-5, "raio ficou preso: {}", diff(&zap, 5.0, 13.9));
        for (nome, rattle, wind, min) in [("lataria", 1.0, 0.0, 0.004), ("vento", 0.0, 1.0, 0.01), ("os dois", 1.0, 1.0, 0.01)] {
            let x = run(0, &|f, c| {
                if f == 2 * sr {
                    c.set_car_wear(rattle, wind)
                } else if f == 6 * sr {
                    c.set_car_wear(0.0, 0.0)
                }
            });
            check(&x, nome);
            assert!(diff(&x, 0.0, 2.0) < 1e-6);
            assert!(diff(&x, 4.0, 6.0) > min, "{nome} nao se ouve: {}", diff(&x, 4.0, 6.0));
            assert!(diff(&x, 11.0, 13.9) < 1e-5, "{nome} ficou preso: {}", diff(&x, 11.0, 13.9));
        }
        for mode in [1u8, 2, 3, 4, 5] {
            let calm = run(mode, &|_, _| ());
            let hit = run(mode, &|f, c| {
                if f % sr == 0 {
                    c.zap(1.0);
                    c.set_car_wear(1.0, 1.0);
                }
            });
            assert!(calm == hit, "modo {mode} mudou fora do carro");
        }
        // Um carro fuleiro tem menos grave e menos agudo que um comum; zero e o som de sempre.
        let tone = |hpf: u32, lpf: u32, hz: f32| {
            let ctrl = Arc::new(SpatialControl::new());
            ctrl.set_full(0.0, 0.0, 1.0, 0, 0.0);
            ctrl.set_native_filters(lpf, hpf);
            let v: Vec<f32> = (0..sr * 2)
                .flat_map(|i| {
                    let v = 0.2 * (i as f32 / sr as f32 * hz * std::f32::consts::TAU).sin();
                    [v, v]
                })
                .collect();
            let src = SpatialSource::new(VecStereoSource::new(v, sr as u32), ctrl, 0.0, 2.0, false).with_static_gain(Some(1.0));
            rms(&src.skip(sr).collect::<Vec<_>>())
        };
        assert!(tone(150, 7_000, 60.0) < tone(0, 0, 60.0) * 0.6);
        assert!(tone(150, 7_000, 9_000.0) < tone(0, 0, 9_000.0) * 0.8);
        assert!((tone(150, 7_000, 1_000.0) / tone(0, 0, 1_000.0) - 1.0).abs() < 0.08);
    }

    #[test]
    fn lembranca_entra_na_vez_sem_perder_musica() {
        let clock = |order: Vec<usize>, cursor| RadioClock {
            order,
            cursor,
            track_started_at: Instant::now(),
            paused_elapsed: None,
        };
        // Ainda ia tocar: troca de lugar, nada se perde.
        let mut c = clock(vec![4, 1, 3, 0, 2], 1);
        assert!(c.bring(0));
        assert_eq!((c.order[c.cursor], c.order.clone()), (0, vec![4, 0, 3, 1, 2]));
        // Ja tocou nesta fila: entra a mais, as outras continuam todas.
        let mut c = clock(vec![4, 1, 3, 0, 2], 3);
        assert!(c.bring(4));
        assert_eq!((c.order[c.cursor], c.order.clone()), (4, vec![4, 1, 3, 4, 0, 2]));
        // Cursor alem do fim e fila vazia.
        let mut c = clock(vec![2, 0, 1], 7);
        assert!(c.bring(1));
        assert_eq!(c.order[c.cursor], 1);
        assert!(!clock(vec![], 0).bring(1));
    }

    #[test]
    fn club_video_cue_classifies_anime_and_funk_tracks() {
        assert_eq!(
            classify_club_video_cue("13_Anime", "Mesmerizer", "32ki feat. Hatsune Miku", "mesmerizer.mp3"),
            2
        );
        assert_eq!(
            classify_club_video_cue("13_Anime", "M@GICAL CURE! LOVE SHOT!", "SAWTOWNE", "magical_cure.mp3"),
            3
        );
        assert_eq!(
            classify_club_video_cue("13_Anime", "Miku", "Anamanaguchi", "miku.mp3"),
            1
        );
        assert_eq!(
            classify_club_video_cue("09_Balada_VIP", "Baile Pesadao", "MC Ryan SP", "mc_ryan.mp3"),
            6
        );
        assert_eq!(
            classify_club_video_cue("09_Balada_VIP", "Blinding Lights", "The Weeknd", "blinding_lights.mp3"),
            0
        );
        assert_eq!(
            classify_club_video_cue("04_Afterhours", "Nightcall", "Kavinsky", "nightcall.mp3"),
            0
        );
    }
}
