//! Tear-free double-buffered shared-memory state + anti-aliased TrueType UI canvas bridge
//! for VISE ABI 1.1 (`vise.memory.read_string` / `vise.memory.read` -> `vise.ui.canvas_*`,
//! 100% DLSS-FG safe) plus atomic command reader for `scripts/.data/vicewaves.json`.

use crate::player::{PlaybackSnapshot, PlayerCmd};
use crate::stations::StationMode;
use crate::ui_render::{
    footer_bytes, header_bytes, modal_bytes, tile_px, toast_bytes, ui_ss, FOOTER_BYTES, FOOTER_H, FOOTER_W,
    HEADER_BYTES, HEADER_H, HEADER_W, MODAL_BYTES, MODAL_H, MODAL_W, TILE_BYTES, TILE_DIM,
    TOAST_BYTES, TOAST_H, TOAST_W, UI_SS_MAX,
};
use std::cell::UnsafeCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{fence, AtomicU64, AtomicUsize, Ordering};
use std::time::SystemTime;

const CHUNK_COUNT: usize = 6;
const CHUNK_BYTES: usize = 3900; // safely below VISE read_string's 4096-byte cap
const HEADER_BYTES_WIRE: usize = 64;

/// 12 tile canvases + 1 header + 1 footer + 1 toast = 15 active canvases (strictly <= VISE's 16 cap).
pub const MAX_TILE_SLOTS: usize = 12;

/// Up to 96 rendered wheel-station covers (`236x236` RGBA8 each, in `.bss`) so Luau can upload
/// and swap the 16 fixed radio-wheel slots in-place via `vise.gameui.picture_rgba` without ever
/// hitting VISE's 16-picture cap or `picture_release` refcount locks.
pub const MAX_WHEEL_TILE_SLOTS: usize = 96;

struct SyncBuffer<const N: usize>(UnsafeCell<[u8; N]>);
unsafe impl<const N: usize> Sync for SyncBuffer<N> {}

impl<const N: usize> SyncBuffer<N> {
    const fn new() -> Self {
        Self(UnsafeCell::new([0u8; N]))
    }

    fn addr_hex(&self) -> String {
        format!("0x{:016X}", self.0.get() as usize)
    }

    unsafe fn write_nul(&self, bytes: &[u8]) {
        let dst = &mut *self.0.get();
        let n = bytes.len().min(N - 1);
        dst[..n].copy_from_slice(&bytes[..n]);
        dst[n] = 0;
    }

    unsafe fn write_raw(&self, bytes: &[u8]) {
        let dst = &mut *self.0.get();
        let n = bytes.len().min(N);
        dst[..n].copy_from_slice(&bytes[..n]);
    }
}

static HEADER_BUF: SyncBuffer<HEADER_BYTES_WIRE> = SyncBuffer::new();
static BUF0: [SyncBuffer<CHUNK_BYTES>; CHUNK_COUNT] = [
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
];
static BUF1: [SyncBuffer<CHUNK_BYTES>; CHUNK_COUNT] = [
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
];

static TILE_SLOTS: [SyncBuffer<TILE_BYTES>; MAX_TILE_SLOTS] = [
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
    SyncBuffer::new(),
];
static TILE_GENS: [AtomicU64; MAX_TILE_SLOTS] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];

static WHEEL_TILE_BANK: [SyncBuffer<TILE_BYTES>; MAX_WHEEL_TILE_SLOTS] =
    [const { SyncBuffer::new() }; MAX_WHEEL_TILE_SLOTS];

static HEADER_UI_SLOT: SyncBuffer<{ HEADER_BYTES * (UI_SS_MAX * UI_SS_MAX) as usize }> = SyncBuffer::new();
static HEADER_UI_GEN: AtomicU64 = AtomicU64::new(0);

static FOOTER_UI_SLOT: SyncBuffer<{ FOOTER_BYTES * (UI_SS_MAX * UI_SS_MAX) as usize }> = SyncBuffer::new();
static FOOTER_UI_GEN: AtomicU64 = AtomicU64::new(0);

static TOAST_UI_SLOT: SyncBuffer<{ TOAST_BYTES * (UI_SS_MAX * UI_SS_MAX) as usize }> = SyncBuffer::new();
static TOAST_UI_GEN: AtomicU64 = AtomicU64::new(0);

static MODAL_UI_SLOT: SyncBuffer<{ MODAL_BYTES * (UI_SS_MAX * UI_SS_MAX) as usize }> = SyncBuffer::new();
static MODAL_UI_GEN: AtomicU64 = AtomicU64::new(0);

static ACTIVE_BUF: AtomicUsize = AtomicUsize::new(0);
static STATE_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn write_tile_surface(slot: usize, rgba: &[u8]) -> Option<u64> {
    if slot >= MAX_TILE_SLOTS || rgba.len() != (tile_px() * tile_px() * 4) as usize {
        return None;
    }
    unsafe {
        TILE_SLOTS[slot].write_raw(rgba);
    }
    fence(Ordering::Release);
    Some(TILE_GENS[slot].fetch_add(1, Ordering::AcqRel) + 1)
}

/// Aba Extras: quantos cartoes ha e qual pagina esta pintada nas superficies 0..6 (o Luau so mostra a dela).
pub static EXTRAS_TOTAL: AtomicUsize = AtomicUsize::new(7);
pub static EXTRAS_PAGE: AtomicUsize = AtomicUsize::new(0);

pub fn tile_surface_gen(slot: usize) -> u64 {
    if slot >= MAX_TILE_SLOTS {
        return 0;
    }
    TILE_GENS[slot].load(Ordering::Acquire)
}

pub fn write_wheel_tile(idx: usize, rgba: &[u8]) {
    if idx >= MAX_WHEEL_TILE_SLOTS || rgba.len() != TILE_BYTES {
        return;
    }
    unsafe {
        WHEEL_TILE_BANK[idx].write_raw(rgba);
    }
    fence(Ordering::Release);
}

pub fn write_header_surface(rgba: &[u8]) -> Option<u64> {
    if rgba.len() != header_bytes() {
        return None;
    }
    unsafe {
        HEADER_UI_SLOT.write_raw(rgba);
    }
    fence(Ordering::Release);
    Some(HEADER_UI_GEN.fetch_add(1, Ordering::AcqRel) + 1)
}

pub fn write_footer_surface(rgba: &[u8]) -> Option<u64> {
    if rgba.len() != footer_bytes() {
        return None;
    }
    unsafe {
        FOOTER_UI_SLOT.write_raw(rgba);
    }
    fence(Ordering::Release);
    Some(FOOTER_UI_GEN.fetch_add(1, Ordering::AcqRel) + 1)
}

pub fn write_toast_surface(rgba: &[u8]) -> Option<u64> {
    if rgba.len() != toast_bytes() {
        return None;
    }
    unsafe {
        TOAST_UI_SLOT.write_raw(rgba);
    }
    fence(Ordering::Release);
    Some(TOAST_UI_GEN.fetch_add(1, Ordering::AcqRel) + 1)
}

pub fn write_modal_surface(rgba: &[u8]) -> Option<u64> {
    if rgba.len() != modal_bytes() {
        return None;
    }
    unsafe {
        MODAL_UI_SLOT.write_raw(rgba);
    }
    fence(Ordering::Release);
    Some(MODAL_UI_GEN.fetch_add(1, Ordering::AcqRel) + 1)
}

fn sanitize(s: &str) -> String {
    s.replace(['\r', '\n', '|'], " ")
}

/// Encodes PlaybackSnapshot into a compact line-oriented wire format parsed directly by Luau.
pub fn encode_wire_state(snap: &PlaybackSnapshot) -> String {
    let mut out = String::with_capacity(1400);
    let mode_str = match snap.active_mode {
        Some(StationMode::Podcast) => "podcast",
        Some(StationMode::Radio) => "radio",
        None => "",
    };
    let active_slot = snap
        .active_cover_slot
        .map(|s| s.to_string())
        .unwrap_or_default();
    let header_gen = HEADER_UI_GEN.load(Ordering::Acquire);
    let footer_gen = FOOTER_UI_GEN.load(Ordering::Acquire);
    let toast_gen = TOAST_UI_GEN.load(Ordering::Acquire);
    let modal_gen = MODAL_UI_GEN.load(Ordering::Acquire);

    let obs_line = if snap.obs_seq > 0 && (snap.obs_lo != 0 || snap.obs_hi != 0) {
        let mut raw16 = [0u8; 16];
        raw16[..8].copy_from_slice(&snap.obs_lo.to_le_bytes());
        raw16[8..].copy_from_slice(&snap.obs_hi.to_le_bytes());
        let mut hex = String::with_capacity(32);
        for b in raw16 {
            hex.push_str(&format!("{b:02X}"));
        }
        format!("{hex}|{}|{}", snap.obs_station_hash, snap.obs_seq)
    } else {
        String::new()
    };

    let we_line = if snap.we_vol > 0.002 && snap.we_station_hash != 0 {
        format!(
            "{}|{}|{:.2}|{:.2}|{:.2}|{:.3}|{}|{}|{}|{}|{}|{:.3}|{}|{}|{:.1}|{:.2}|{}|{:.1}|{:.2}",
            snap.we_id,
            snap.we_station_hash,
            snap.we_x,
            snap.we_y,
            snap.we_z,
            snap.we_vol,
            if snap.we_indoor { 1 } else { 0 },
            snap.we_seq,
            snap.we_vt_kind,
            snap.we_lpf_hz,
            snap.we_hpf_hz,
            snap.we_env_wet,
            snap.we_occ_pct,
            snap.we_eq0_hz,
            snap.we_eq0_db,
            snap.we_eq0_q,
            snap.we_eq1_hz,
            snap.we_eq1_db,
            snap.we_eq1_q,
        )
    } else {
        String::new()
    };

    let extra_gens: String = (0..6).map(|i| tile_surface_gen(i).to_string()).collect::<Vec<_>>().join(",");
    out.push_str(&format!(
        "A={}\nN={}\nM={}\nC={}\nKS={}\nHG={}\nFG={}\nNG={}\nMG={}\nEG={}\nEC={}\nEP={}\nP={}\nU={}\nZ={}\nV={}\nMF={}\nCG={}\nT={}\nA2={}\nOE={}\nWE={}\nI={}\nL={}\nE={:.2}\nD={:.2}\nO={:.3}\nK2={:.3}\nR={}\nX={}\nUS={}\nTP={}\n",
        sanitize(snap.active_station.as_deref().unwrap_or("")),
        sanitize(snap.active_name.as_deref().unwrap_or("")),
        mode_str,
        sanitize(snap.active_accent.as_deref().unwrap_or("")),
        active_slot,
        header_gen,
        footer_gen,
        toast_gen,
        modal_gen,
        extra_gens,
        EXTRAS_TOTAL.load(Ordering::Acquire),
        EXTRAS_PAGE.load(Ordering::Acquire),
        if snap.playing { 1 } else { 0 },
        if snap.paused { 1 } else { 0 },
        if snap.auto_paused { 1 } else { 0 },
        if snap.is_vinheta { 1 } else { 0 },
        if snap.mission_active { 1 } else { 0 },
        snap.clubs_gen,
        sanitize(&snap.track_title),
        sanitize(&snap.track_artist),
        obs_line,
        we_line,
        snap.track_index,
        snap.track_count,
        snap.elapsed,
        snap.duration,
        snap.volume,
        snap.duck,
        sanitize(&snap.stations_dir),
        sanitize(snap.error.as_deref().unwrap_or("")),
        format!("{:.3}", ui_ss()),
        tile_px(),
    ));

    for st in &snap.stations {
        let sm = match st.mode {
            StationMode::Podcast => "podcast",
            StationMode::Radio => "radio",
        };
        let slot_str = st.cover_slot.map(|s| s.to_string()).unwrap_or_default();
        let tgen = st.cover_slot.map(tile_surface_gen).unwrap_or(0);
        let club_flag = if st.club { 1 } else { 0 };
        let wheel_flag = match st.wheel {
            Some(true) => "1",
            Some(false) => "0",
            None => "",
        };
        let live_flag = if st.is_live { 1 } else { 0 };
        out.push_str(&format!(
            "ST|{}|{}|{}|{}|{}|{}|{}|{}|{}|{:.1}|{}|{}|{}|{}|{}\n",
            sanitize(&st.id),
            sanitize(&st.name),
            sanitize(&st.subtitle),
            sm,
            sanitize(&st.accent),
            slot_str,
            st.track_count,
            st.vinheta_count,
            st.saved_track,
            st.saved_pos,
            tgen,
            sanitize(&st.category),
            club_flag,
            wheel_flag,
            live_flag,
        ));
    }
    out
}

pub fn publish_state(snap: &PlaybackSnapshot) {
    let encoded = encode_wire_state(snap);
    let bytes = encoded.as_bytes();
    let next_buf = 1 - ACTIVE_BUF.load(Ordering::Relaxed);
    let target = if next_buf == 0 { &BUF0 } else { &BUF1 };

    let mut chunk_count = 0usize;
    let mut offset = 0usize;
    while offset < bytes.len() && chunk_count < CHUNK_COUNT {
        let mut end = (offset + CHUNK_BYTES - 1).min(bytes.len());
        while end > offset && !encoded.is_char_boundary(end) {
            end -= 1;
        }
        unsafe {
            target[chunk_count].write_nul(&bytes[offset..end]);
        }
        offset = end;
        chunk_count += 1;
    }
    if chunk_count == 0 {
        unsafe {
            target[0].write_nul(b"");
        }
        chunk_count = 1;
    }

    fence(Ordering::Release);
    ACTIVE_BUF.store(next_buf, Ordering::Release);
    let seq = STATE_SEQ.fetch_add(1, Ordering::AcqRel) + 1;
    let header = format!("{seq}|{next_buf}|{chunk_count}");
    unsafe {
        HEADER_BUF.write_nul(header.as_bytes());
    }
}

pub fn write_bridge_module(scripts_dir: &Path, uses_events: bool) -> std::io::Result<()> {
    let lib_dir = scripts_dir.join("lib");
    fs::create_dir_all(&lib_dir)?;
    let target = lib_dir.join("vicewaves_bridge.luau");

    let tile_addrs: Vec<String> = TILE_SLOTS
        .iter()
        .map(|slot| format!("\"{}\"", slot.addr_hex()))
        .collect();

    let wheel_tile_addrs: Vec<String> = WHEEL_TILE_BANK
        .iter()
        .map(|slot| format!("\"{}\"", slot.addr_hex()))
        .collect();

    let buf0_addrs: Vec<String> = BUF0.iter().map(|b| format!("\"{}\"", b.addr_hex())).collect();
    let buf1_addrs: Vec<String> = BUF1.iter().map(|b| format!("\"{}\"", b.addr_hex())).collect();

    let content = format!(
        "--!strict\n\
         -- Auto-generated at runtime by plugins/vicewaves_audio.asi\n\
         return {{\n\
             header = \"{}\" :: string?,\n\
             buf0 = {{ {} }},\n\
             buf1 = {{ {} }},\n\
             tile_dim = {},\n\
             tiles = {{ {} }},\n\
             wheel_tiles = {{ {} }},\n\
             header_ui = {{ addr = \"{}\", w = {}, h = {} }},\n\
             footer_ui = {{ addr = \"{}\", w = {}, h = {} }},\n\
             toast_ui = {{ addr = \"{}\", w = {}, h = {} }},\n\
             -- w/h acima sao do tamanho base (1x); o fator vigente vem no estado (`US`).\n\
             modal_ui = {{ addr = \"{}\", w = {}, h = {} }},\n\
             uses_events = {},\n\
         }}\n",
        HEADER_BUF.addr_hex(),
        buf0_addrs.join(", "),
        buf1_addrs.join(", "),
        TILE_DIM,
        tile_addrs.join(", "),
        wheel_tile_addrs.join(", "),
        HEADER_UI_SLOT.addr_hex(),
        HEADER_W,
        HEADER_H,
        FOOTER_UI_SLOT.addr_hex(),
        FOOTER_W,
        FOOTER_H,
        TOAST_UI_SLOT.addr_hex(),
        TOAST_W,
        TOAST_H,
        MODAL_UI_SLOT.addr_hex(),
        MODAL_W,
        MODAL_H,
        uses_events,
    );
    fs::write(target, content)
}

pub fn clear_bridge_module(scripts_dir: &Path) {
    let target = scripts_dir.join("lib").join("vicewaves_bridge.luau");
    let _ = fs::write(
        target,
        "--!strict\n\
         -- vicewaves_audio.asi unloaded\n\
         return {\n\
             header = nil :: string?,\n\
             buf0 = {} :: { string },\n\
             buf1 = {} :: { string },\n\
             tile_dim = 236,\n\
             tiles = {} :: { string },\n\
             wheel_tiles = {} :: { string },\n\
             header_ui = nil :: any,\n\
             footer_ui = nil :: any,\n\
             toast_ui = nil :: any,\n\
             modal_ui = nil :: any,\n\
         }\n",
    );
}

pub struct StorageCmdPoller {
    path: PathBuf,
    last_mtime: Option<SystemTime>,
    last_seq: u64,
}

impl StorageCmdPoller {
    pub fn new(scripts_dir: &Path) -> Self {
        let path = scripts_dir.join(".data").join("vicewaves.json");
        let mut poller = Self {
            path,
            last_mtime: None,
            last_seq: 0,
        };
        if let Some((mtime, seq, _)) = poller.read_file() {
            poller.last_mtime = mtime;
            poller.last_seq = seq;
        }
        poller
    }

    pub fn poll(&mut self) -> Option<PlayerCmd> {
        let meta = fs::metadata(&self.path).ok()?;
        let mtime = meta.modified().ok();
        if mtime.is_some() && mtime == self.last_mtime {
            return None;
        }
        let (new_mtime, seq, cmd) = self.read_file()?;
        self.last_mtime = new_mtime;
        if seq > self.last_seq {
            self.last_seq = seq;
            return cmd;
        }
        None
    }

    fn read_file(&self) -> Option<(Option<SystemTime>, u64, Option<PlayerCmd>)> {
        let mtime = fs::metadata(&self.path).ok()?.modified().ok();
        let raw = fs::read_to_string(&self.path).ok()?;
        let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let cmd_val = val.get("cmd")?;
        let seq = cmd_val
            .get("seq")?
            .as_u64()
            .or_else(|| cmd_val.get("seq")?.as_f64().map(|f| f as u64))?;
        let cmd = serde_json::from_value::<PlayerCmd>(cmd_val.clone()).ok();
        Some((mtime, seq, cmd))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stations::StationSummary;

    #[test]
    fn encodes_and_publishes_state_cleanly() {
        let snap = PlaybackSnapshot {
            active_station: Some("02_Treino_Academia".into()),
            active_name: Some("Treino Academia".into()),
            active_mode: Some(StationMode::Radio),
            active_accent: Some("#ff7a1a".into()),
            active_cover_slot: Some(1),
            playing: true,
            paused: false,
            auto_paused: false,
            is_vinheta: false,
            mission_active: false,
            clubs_gen: 1,
            track_title: "Vice Gym Synth 132BPM".into(),
            track_artist: "ViceWaves Studio".into(),
            obs_lo: 0,
            obs_hi: 0,
            obs_station_hash: 0,
            obs_seq: 0,
            we_id: 42,
            we_station_hash: 0x1234,
            we_x: 10.0,
            we_y: 20.0,
            we_z: 3.0,
            we_vol: 0.75,
            we_indoor: true,
            we_seq: 7,
            we_vt_kind: 1,
            we_lpf_hz: 8200,
            we_hpf_hz: 140,
            we_env_wet: 0.45,
            we_occ_pct: 32,
            we_eq0_hz: 1200,
            we_eq0_db: -3.5,
            we_eq0_q: 1.40,
            we_eq1_hz: 4500,
            we_eq1_db: -2.0,
            we_eq1_q: 1.10,
            track_index: 0,
            track_count: 1,
            elapsed: 5.5,
            duration: 20.0,
            volume: 0.75,
            duck: 1.0,
            stations_dir: "scripts/vicewaves_stations".into(),
            error: None,
            stations: vec![StationSummary {
                id: "02_Treino_Academia".into(),
                name: "Treino Academia".into(),
                subtitle: "Academia • BPM Alto & Hype".into(),
                badge: "TREINO".into(),
                category: "Treino & Podcasts".into(),
                club: false,
                wheel: None,
                mode: StationMode::Radio,
                accent: "#ff7a1a".into(),
                cover_slot: Some(1),
                is_live: false,
                track_count: 1,
                vinheta_count: 1,
                saved_track: 0,
                saved_pos: 0.0,
            }],
        };

        let wire = encode_wire_state(&snap);
        assert!(wire.contains("A=02_Treino_Academia\n"));
        assert!(wire.contains("MF=0\n"));
        assert!(wire.contains("CG=1\n"));
        assert!(wire.contains("HG="));
        assert!(wire.contains("FG="));
        assert!(wire.contains("NG="));
        assert!(wire.contains("WE=42|4660|10.00|20.00|3.00|0.750|1|7|1|8200|140|0.450|32|1200|-3.5|1.40|4500|-2.0|1.10\n"));
        assert!(wire.contains("ST|02_Treino_Academia|Treino Academia|Academia • BPM Alto & Hype|radio|#ff7a1a|1|"));
        publish_state(&snap);
    }

    #[test]
    fn wheel_tile_bank_writes_and_exports_addresses() {
        let mut rgba = vec![0x2Au8; TILE_BYTES];
        rgba[0] = 0xDE;
        rgba[1] = 0xAD;
        rgba[2] = 0xBE;
        rgba[3] = 0xEF;

        write_wheel_tile(0, &rgba);
        unsafe {
            let buf = &*WHEEL_TILE_BANK[0].0.get();
            assert_eq!(&buf[..4], &[0xDE, 0xAD, 0xBE, 0xEF]);
            assert_eq!(buf[TILE_BYTES - 1], 0x2A);
        }

        // Wrong length and out-of-bounds must be harmless no-ops.
        let bad = vec![0xFFu8; 16];
        write_wheel_tile(0, &bad);
        write_wheel_tile(MAX_WHEEL_TILE_SLOTS, &rgba);
        unsafe {
            let buf = &*WHEEL_TILE_BANK[0].0.get();
            assert_eq!(&buf[..4], &[0xDE, 0xAD, 0xBE, 0xEF]);
        }

        let tmp = std::env::temp_dir().join(format!(
            "vicewaves_bridge_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        write_bridge_module(&tmp, true).expect("write_bridge_module");
        let generated = fs::read_to_string(tmp.join("lib").join("vicewaves_bridge.luau"))
            .expect("read generated bridge");
        let _ = fs::remove_dir_all(&tmp);

        let line = generated
            .lines()
            .find(|l| l.trim_start().starts_with("wheel_tiles = {"))
            .expect("wheel_tiles line present");
        let count = line.matches("\"0x").count();
        assert_eq!(count, MAX_WHEEL_TILE_SLOTS);
    }
}
