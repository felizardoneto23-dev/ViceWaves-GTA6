//! ViceWaves Audio Engine — VISE Core ABI 1.1+ plugin (`plugins/vicewaves_audio.asi`).
//! Works on VISE v0.4.0 (ABI 1.1 via double-buffered shared memory + `.data/vicewaves.json`)
//! and automatically uses the host JSON event bus on VISE ABI 1.3+.
//!
//! Robustness contract for every `extern "C"` entry point the host calls:
//! * a Rust panic NEVER crosses the FFI boundary (that aborts the whole game process): each
//!   entry point runs inside [`ffi_guard`] and returns a safe default instead;
//! * a poisoned `STATE` mutex is recovered ([`lock_state`]) instead of silently disabling the mod;
//! * panic messages from any plugin thread are queued by the panic hook and written to
//!   `vise.log` from the game tick thread (rate-limited), never lost on an invisible stderr;
//! * automatic audio-engine restarts are bounded by [`RestartLimiter`] (no restart loop).

pub mod bridge;
mod live_covers;
mod mods;
mod carros;
mod moteis;
mod forecast;
mod regions;
pub mod mood;
pub mod native_meta;
pub mod player;
pub mod rotation;
mod decode;
mod memories;
pub mod stations;
pub mod stream;
pub mod ui_render;
pub mod vise_abi;
pub mod world_radio;

use player::{AudioEngine, PlayerCmd};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use vise_abi::{
    ViseHandle, ViseHostApiV11, ViseHostApiV13, VisePluginInfoV1, ViseStrView, VISE_ABI_MAJOR,
    VISE_ABI_MINOR_MIN, VISE_ERR_ABI_MISMATCH, VISE_ERR_INTERNAL, VISE_ERR_INVALID_ARG,
    VISE_EVENT_EMIT_DEFERRED, VISE_EVENT_EMIT_EXCLUDE_SELF, VISE_LOG_INFO, VISE_LOG_WARN, VISE_OK,
};

const PLUGIN_NAME: &[u8] = b"ViceWaves Audio";
/// Vem do `Cargo.toml`: um lugar so para trocar a cada versao.
const PLUGIN_VERSION: &str = env!("CARGO_PKG_VERSION");
const PLUGIN_AUTHOR: &[u8] = b"ViceWaves";

const EVENT_CMD: &str = "vicewaves:cmd";
const EVENT_BEAT: &str = "vicewaves:beat";
const EVENT_KICK: &str = "vicewaves:kick";
const EVENT_CARS: &str = "vicewaves:cars";
const EVENT_WHEEL: &str = "vicewaves:carrossel";
const EVENT_CLUB_LIGHTS: &str = "vicewaves:club_lights";

static BEAT_TICK: AtomicU32 = AtomicU32::new(0);
static LAST_KICK: AtomicU32 = AtomicU32::new(0);
static BEAT_WAS_ACTIVE: AtomicBool = AtomicBool::new(false);
static WHEEL_WAS_OPEN: AtomicBool = AtomicBool::new(false);
static WHEEL_BEAT: AtomicU32 = AtomicU32::new(0);

/// Max automatic engine restarts inside [`RESTART_WINDOW`] before giving up (until reload).
const MAX_RESTARTS: usize = 3;
const RESTART_WINDOW: Duration = Duration::from_secs(60);
/// Max panic/error lines flushed to `vise.log` per tick, and queue cap (oldest dropped).
const MAX_LOG_LINES_PER_TICK: usize = 2;

/// If GTA VI stops calling the host tick callback for this long (e.g. Start/Esc Pause Map
/// suspends the script VM), immediately pause all ViceWaves audio threads until ticks resume.
pub(crate) const GAME_TICK_SUSPEND_MS: u64 = 350;

static PLUGIN_START: OnceLock<Instant> = OnceLock::new();
static SEEN_GAME_TICK: AtomicBool = AtomicBool::new(false);
static LAST_GAME_TICK_MS: AtomicU64 = AtomicU64::new(0);

#[inline]
fn monotonic_ms() -> u64 {
    let start = PLUGIN_START.get_or_init(Instant::now);
    start.elapsed().as_millis() as u64
}

pub(crate) fn record_game_tick() {
    LAST_GAME_TICK_MS.store(monotonic_ms(), Ordering::Release);
    SEEN_GAME_TICK.store(true, Ordering::Release);
}

pub(crate) fn is_game_vm_suspended() -> bool {
    if !SEEN_GAME_TICK.load(Ordering::Acquire) {
        return false;
    }
    let last = LAST_GAME_TICK_MS.load(Ordering::Acquire);
    monotonic_ms().saturating_sub(last) >= GAME_TICK_SUSPEND_MS
}
const MAX_QUEUED_ERRORS: usize = 32;

struct PluginState {
    host: *const ViseHostApiV11,
    has_events: bool,
    poll_storage: bool,
    tick_handle: ViseHandle,
    event_handle: ViseHandle,
    club_lights_event_handle: ViseHandle,
    scripts_dir: PathBuf,
    stations_dir: PathBuf,
    engine: AudioEngine,
    restarts: RestartLimiter,
}

unsafe impl Send for PluginState {}

static STATE: Mutex<Option<PluginState>> = Mutex::new(None);

/// Panic/error lines waiting to be written to `vise.log` by the tick thread.
static PENDING_ERRORS: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// Locks `STATE`, recovering the data if a previous holder panicked (poisoned mutex).
/// Without this, one panic while the lock is held would make every later call return early
/// and the mod would go silent until the game restarts.
fn lock_state() -> MutexGuard<'static, Option<PluginState>> {
    STATE.lock().unwrap_or_else(|poisoned| {
        STATE.clear_poison();
        poisoned.into_inner()
    })
}

pub(crate) fn queue_error(msg: String) {
    let mut q = PENDING_ERRORS.lock().unwrap_or_else(|p| {
        PENDING_ERRORS.clear_poison();
        p.into_inner()
    });
    if q.len() >= MAX_QUEUED_ERRORS {
        q.pop_front();
    }
    // Collapse identical consecutive messages (e.g. a decoder panicking on every frame).
    if q.back().map(|last| last == &msg).unwrap_or(false) {
        return;
    }
    q.push_back(msg);
}

fn drain_errors(max: usize) -> Vec<String> {
    let mut q = PENDING_ERRORS.lock().unwrap_or_else(|p| {
        PENDING_ERRORS.clear_poison();
        p.into_inner()
    });
    let n = q.len().min(max);
    q.drain(..n).collect()
}

/// Runs an FFI entry point body; a panic is converted into a queued log line + `default`.
fn ffi_guard<R>(entry: &'static str, default: R, body: impl FnOnce() -> R) -> R {
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(v) => v,
        Err(_) => {
            queue_error(format!("ViceWaves: erro interno contido em {entry}; o jogo segue normal."));
            default
        }
    }
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "panic sem mensagem".to_string()
        };
        let place = info
            .location()
            .map(|l| format!(" ({}:{})", l.file(), l.line()))
            .unwrap_or_default();
        let thread = std::thread::current();
        let tname = thread.name().unwrap_or("?");
        queue_error(format!("ViceWaves panic [thread {tname}]{place}: {msg}"));
    }));
}

/// Last logged game radio level and when, for throttling the calibration telemetry.
static CALIB_LAST: Mutex<Option<(f32, Instant)>> = Mutex::new(None);
const CALIB_MIN_DELTA_DB: f32 = 1.5;
const CALIB_MIN_INTERVAL: Duration = Duration::from_secs(2);

/// Decides whether the game's requested frontend radio level is worth a log line.
fn calib_should_log(last: Option<(f32, Instant)>, db: f32, now: Instant) -> bool {
    match last {
        None => true,
        Some((prev, at)) => {
            (db - prev).abs() >= CALIB_MIN_DELTA_DB && now.duration_since(at) >= CALIB_MIN_INTERVAL
        }
    }
}

static VOL_DIAG_LAST: Mutex<Option<Instant>> = Mutex::new(None);
static WE_DIAG_LAST: Mutex<Option<((u64, u32, bool), Instant)>> = Mutex::new(None);

fn world_emitter_diag_line() -> Option<String> {
    let em = native_meta::latest_any_world_emitter()?;
    let key = (em.emitter_id, em.station_hash, em.is_ours);
    let now = Instant::now();
    let mut last = WE_DIAG_LAST.lock().unwrap_or_else(|p| {
        WE_DIAG_LAST.clear_poison();
        p.into_inner()
    });
    if let Some((prev_key, at)) = *last {
        if prev_key == key || now.duration_since(at) < Duration::from_secs(2) {
            return None;
        }
    }
    *last = Some((key, now));
    let boost_suffix = match native_meta::last_speaker_boost() {
        Some((h, raw_db, out_db)) if h == em.station_hash => {
            format!(" boost=({raw_db:+.1}->{out_db:+.1}dB)")
        }
        _ => String::new(),
    };
    Some(format!(
        "ViceWaves emitter_mundo: vt=0x{:X} hash=0x{:08X} pos=({:.1},{:.1},{:.1}) vol={:.2} indoor={} ours={}{}",
        em.vt_rva, em.station_hash, em.x, em.y, em.z, em.eff_vol, em.is_indoor, em.is_ours, boost_suffix
    ))
}

/// A cada 2 min, uma linha dizendo se o medidor do volume do radio do jogo esta recebendo dados.
fn vol_hook_diag_line() -> Option<String> {
    use std::sync::atomic::Ordering;
    let now = Instant::now();
    let mut last = VOL_DIAG_LAST.lock().unwrap_or_else(|p| {
        VOL_DIAG_LAST.clear_poison();
        p.into_inner()
    });
    match *last {
        None => {
            *last = Some(now);
            return None;
        }
        Some(at) if now.duration_since(at) < Duration::from_secs(120) => return None,
        _ => {}
    }
    *last = Some(now);
    let (db, seq) = native_meta::game_radio_db();
    Some(format!(
        "ViceWaves medidor: chamadas={} slot_vazio={} sem_trampolim={} leituras={} ultimo={}",
        native_meta::VOL_HOOK_CALLS.load(Ordering::Relaxed),
        native_meta::VOL_HOOK_EMPTY.load(Ordering::Relaxed),
        native_meta::VOL_HOOK_NOTRAMP.load(Ordering::Relaxed),
        seq,
        db.map(|d| format!("{d:+.1} dB")).unwrap_or_else(|| "nenhum".into())
    ))
}

fn calibration_log_line() -> Option<String> {
    let (db, _seq) = native_meta::game_radio_db();
    let db = db?;
    let now = Instant::now();
    let mut last = CALIB_LAST.lock().unwrap_or_else(|p| {
        CALIB_LAST.clear_poison();
        p.into_inner()
    });
    if !calib_should_log(*last, db, now) {
        return None;
    }
    *last = Some((db, now));
    Some(format!(
        "ViceWaves calibracao: radio do jogo pede {db:+.1} dB (slider de radio + mixagem do GTA)"
    ))
}

/// Sliding-window limiter for automatic audio-engine restarts.
#[derive(Debug, Default)]
pub struct RestartLimiter {
    stamps: VecDeque<Instant>,
    gave_up_logged: bool,
}

impl RestartLimiter {
    /// Returns `true` if one more restart is allowed at `now` (and records it).
    pub fn try_acquire(&mut self, now: Instant) -> bool {
        while let Some(&first) = self.stamps.front() {
            if now.duration_since(first) >= RESTART_WINDOW {
                self.stamps.pop_front();
            } else {
                break;
            }
        }
        if self.stamps.len() >= MAX_RESTARTS {
            return false;
        }
        self.stamps.push_back(now);
        self.gave_up_logged = false;
        true
    }

    /// `true` only the first time after the limit is hit (so the warning is logged once).
    pub fn should_log_give_up(&mut self) -> bool {
        if self.gave_up_logged {
            false
        } else {
            self.gave_up_logged = true;
            true
        }
    }
}

extern "C" fn on_cmd_event(_user: *mut c_void, _name: ViseStrView, payload_json: ViseStrView) {
    ffi_guard("on_cmd_event", (), || {
        let raw = unsafe { payload_json.as_str() };
        if raw.is_empty() {
            return;
        }
        let cmd = match serde_json::from_str::<PlayerCmd>(raw) {
            Ok(cmd) => cmd,
            Err(e) => {
                queue_error(format!("ViceWaves: comando JSON invalido: {e}"));
                return;
            }
        };
        let mut guard = lock_state();
        let Some(st) = guard.as_mut() else {
            return;
        };
        if st.engine.send(cmd) {
            return;
        }
        // The audio thread is gone (its receiver was dropped). Restart it, but boundedly.
        if !st.restarts.try_acquire(Instant::now()) {
            if st.restarts.should_log_give_up() {
                queue_error(format!(
                    "ViceWaves: motor de audio falhou {MAX_RESTARTS}x em {}s; reinicio automatico \
                     suspenso. Recarregue os scripts (ou reinicie o jogo).",
                    RESTART_WINDOW.as_secs()
                ));
            }
            return;
        }
        queue_error("ViceWaves: motor de audio reiniciado automaticamente apos falha.".into());
        st.engine = AudioEngine::start(
            st.scripts_dir.clone(),
            st.stations_dir.clone(),
            st.poll_storage,
        );
        if let Ok(retry_cmd) = serde_json::from_str::<PlayerCmd>(raw) {
            let _ = st.engine.send(retry_cmd);
        }
    })
}

fn club_clips_manifest_path(scripts_dir: &std::path::Path) -> PathBuf {
    scripts_dir
        .parent()
        .unwrap_or(scripts_dir)
        .join("mods")
        .join("common")
        .join("movies")
        .join("set_dressing")
        .join("vicewaves_club_clips.json")
}

extern "C" fn on_club_lights_event(
    _user: *mut c_void,
    _name: ViseStrView,
    payload_json: ViseStrView,
) {
    ffi_guard("on_club_lights_event", (), || {
        let raw = unsafe { payload_json.as_str() };
        if raw.is_empty() {
            return;
        }
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(raw) {
            let val = match parsed {
                serde_json::Value::String(inner) => {
                    serde_json::from_str::<serde_json::Value>(&inner)
                        .unwrap_or(serde_json::Value::Null)
                }
                other => other,
            };
            if let Some(mode) = val.get("mode").and_then(|m| m.as_u64()) {
                native_meta::set_club_light_mode(mode as u32);
            }
            if let Some(hour) = val.get("hour").and_then(|h| h.as_i64()) {
                native_meta::set_club_game_hour(hour as i32);
            }
            if val.get("dump_map").and_then(|v| v.as_bool()) == Some(true) {
                native_meta::start_club_light_map_capture();
            }
            if val.get("reload_clips").and_then(|v| v.as_bool()) == Some(true) {
                let scripts_dir = lock_state().as_ref().map(|st| st.scripts_dir.clone());
                if let Some(dir) = scripts_dir {
                    let _ = native_meta::load_club_video_manifest(&club_clips_manifest_path(&dir));
                }
            }
        }
    })
}

extern "C" fn on_tick(_user: *mut c_void, dt_seconds: f64) {
    ffi_guard("on_tick", (), || {
        record_game_tick();
        native_meta::tick_club_light_clock(dt_seconds);
        let (host_ptr, has_events, scripts_dir) = {
            let guard = lock_state();
            let Some(st) = guard.as_ref() else {
                return;
            };
            (
                st.host,
                st.has_events,
                st.scripts_dir.clone(),
            )
        };

        if host_ptr.is_null() {
            return;
        }

        // Flush errors captured on any thread into `vise.log` (game tick thread only).
        for line in stream::take_live_log() {
            unsafe { (*host_ptr).log_msg(VISE_LOG_INFO, &format!("ViceWaves ao vivo: {line}")) };
        }
        for line in drain_errors(MAX_LOG_LINES_PER_TICK) {
            unsafe { (*host_ptr).log_msg(VISE_LOG_WARN, &line) };
        }

        // Calibration telemetry: what radio level the GAME itself is asking for.
        if let Some(line) = calibration_log_line() {
            unsafe { (*host_ptr).log_msg(VISE_LOG_INFO, &line) };
        }
        if let Some(line) = vol_hook_diag_line() {
            unsafe { (*host_ptr).log_msg(VISE_LOG_INFO, &line) };
        }
        if let Some(line) = world_emitter_diag_line() {
            unsafe { (*host_ptr).log_msg(VISE_LOG_INFO, &line) };
        }
        if let Some(line) = native_meta::club_light_diag_line() {
            unsafe { (*host_ptr).log_msg(VISE_LOG_INFO, &line) };
        }
        for line in native_meta::drain_club_video_logs() {
            unsafe { (*host_ptr).log_msg(VISE_LOG_INFO, &line) };
        }
        {
            static WX_SYNC_TICK: AtomicU32 = AtomicU32::new(0);
            let t = WX_SYNC_TICK.fetch_add(1, Ordering::Relaxed);
            if native_meta::take_storm_sky_force_sync() || (t % 60 == 0) {
                if let Some(line) = native_meta::sync_storm_sky_if_needed() {
                    unsafe { (*host_ptr).log_msg(VISE_LOG_INFO, &line) };
                }
            }
        }
        if let Some((map_json, summary)) = native_meta::take_completed_club_light_map_json() {
            let out_path = scripts_dir.join("nine1nine_lights_map.json");
            match std::fs::write(&out_path, map_json.as_bytes()) {
                Ok(_) => unsafe { (*host_ptr).log_msg(VISE_LOG_INFO, &summary) },
                Err(e) => {
                    let msg = format!("ViceWaves club_light_map erro ao gravar {}: {e}", out_path.display());
                    unsafe { (*host_ptr).log_msg(VISE_LOG_WARN, &msg) };
                }
            }
        }

        if has_events {
            // Carrossel de radios: avisa ao abrir, ao fechar e a cada meio segundo enquanto aberto.
            let open = native_meta::radio_wheel_open();
            let beats = WHEEL_BEAT.fetch_add(1, Ordering::Relaxed);
            if WHEEL_WAS_OPEN.swap(open, Ordering::Relaxed) != open || (open && beats % 30 == 0) {
                let wjson = format!("{{\"open\":{open},\"vol\":{:.3}}}", player::wheel_volume());
                unsafe {
                    let host13 = &*(host_ptr as *const ViseHostApiV13);
                    if let Some(emit) = host13.emit_event {
                        emit(
                            host13.v11.ctx,
                            ViseStrView::from_str_borrowed(EVENT_WHEEL),
                            ViseStrView::from_str_borrowed(&wjson),
                            VISE_EVENT_EMIT_DEFERRED | VISE_EVENT_EMIT_EXCLUDE_SELF,
                        );
                    }
                }
            }
            // Uma mensagem por pancada de grave (umas duas por segundo), e so com a escuta ligada.
            let (kicks, force) = player::latest_kick();
            if LAST_KICK.swap(kicks, Ordering::Relaxed) != kicks {
                let kjson = format!("{{\"n\":{kicks},\"s\":{force:.3}}}");
                unsafe {
                    let host13 = &*(host_ptr as *const ViseHostApiV13);
                    if let Some(emit) = host13.emit_event {
                        emit(
                            host13.v11.ctx,
                            ViseStrView::from_str_borrowed(EVENT_KICK),
                            ViseStrView::from_str_borrowed(&kjson),
                            VISE_EVENT_EMIT_DEFERRED | VISE_EVENT_EMIT_EXCLUDE_SELF,
                        );
                    }
                }
            }
            if let Some(line) = carros::health_line() {
                unsafe { (*host_ptr).log_msg(VISE_LOG_INFO, &line) };
            }
            // Os carros com radio perto do jogador, como o proprio jogo os ve.
            if let Some(cars) = carros::take_line() {
                if let Some(line) = carros::first_seen_line(&cars) {
                    unsafe { (*host_ptr).log_msg(VISE_LOG_INFO, &line) };
                }
                let cjson = carros::json(&cars);
                unsafe {
                    let host13 = &*(host_ptr as *const ViseHostApiV13);
                    if let Some(emit) = host13.emit_event {
                        emit(
                            host13.v11.ctx,
                            ViseStrView::from_str_borrowed(EVENT_CARS),
                            ViseStrView::from_str_borrowed(&cjson),
                            VISE_EVENT_EMIT_DEFERRED | VISE_EVENT_EMIT_EXCLUDE_SELF,
                        );
                    }
                }
            }
            if BEAT_TICK.fetch_add(1, Ordering::Relaxed) % 2 == 0 {
                let (bass, air, beat) = player::latest_live_beat();
                let active = bass > 0.005 || air > 0.005 || beat > 0.005;
                let was_active = BEAT_WAS_ACTIVE.swap(active, Ordering::Relaxed);
                if active || was_active {
                    let bjson = format!(
                        "{{\"bass\":{bass:.3},\"air\":{air:.3},\"beat\":{beat:.3}}}"
                    );
                    unsafe {
                        let host13 = &*(host_ptr as *const ViseHostApiV13);
                        if let Some(emit) = host13.emit_event {
                            emit(
                                host13.v11.ctx,
                                ViseStrView::from_str_borrowed(EVENT_BEAT),
                                ViseStrView::from_str_borrowed(&bjson),
                                VISE_EVENT_EMIT_DEFERRED | VISE_EVENT_EMIT_EXCLUDE_SELF,
                            );
                        }
                    }
                }
            }
        }
    })
}

#[no_mangle]
pub extern "C" fn vise_plugin_init(
    host: *const ViseHostApiV11,
    info: *mut VisePluginInfoV1,
) -> i32 {
    ffi_guard("vise_plugin_init", VISE_ERR_INTERNAL, || plugin_init_inner(host, info))
}

fn plugin_init_inner(host: *const ViseHostApiV11, info: *mut VisePluginInfoV1) -> i32 {
    if host.is_null() || info.is_null() {
        return VISE_ERR_INVALID_ARG;
    }
    let host_ref = unsafe { &*host };
    if !host_ref.is_compatible() {
        return VISE_ERR_ABI_MISMATCH;
    }

    install_panic_hook();

    unsafe {
        let out = &mut *info;
        out.size = std::mem::size_of::<VisePluginInfoV1>() as u32;
        out.abi_major = VISE_ABI_MAJOR;
        out.abi_minor = VISE_ABI_MINOR_MIN;
        out.name = ViseStrView::from_bytes(PLUGIN_NAME);
        out.version = ViseStrView::from_bytes(PLUGIN_VERSION.as_bytes());
        out.author = ViseStrView::from_bytes(PLUGIN_AUTHOR);
    }

    let stations_dir = stations::resolve_stations_dir();
    let scripts_dir = stations_dir
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("scripts"));
    if let Err(e) = std::fs::create_dir_all(&stations_dir) {
        host_ref.log_msg(
            VISE_LOG_WARN,
            &format!(
                "ViceWaves: nao criou a pasta de estacoes {}: {e}",
                stations_dir.display()
            ),
        );
    }

    let has_events = host_ref.has_event_bus();
    let poll_storage = !has_events;

    if let Err(e) = bridge::write_bridge_module(&scripts_dir, has_events) {
        host_ref.log_msg(
            VISE_LOG_WARN,
            &format!("ViceWaves: aviso ao gravar vicewaves_bridge.luau: {e}"),
        );
    }

    let clips_manifest = club_clips_manifest_path(&scripts_dir);
    match native_meta::load_club_video_manifest(&clips_manifest) {
        Ok(0) => host_ref.log_msg(
            VISE_LOG_INFO,
            "ViceWaves club_video: sem vicewaves_club_clips.json (modo loop simples ativo)",
        ),
        Ok(n) => host_ref.log_msg(
            VISE_LOG_INFO,
            &format!(
                "ViceWaves club_video: {n} capitulo(s) carregado(s) de {}",
                clips_manifest.display()
            ),
        ),
        Err(e) => host_ref.log_msg(
            VISE_LOG_WARN,
            &format!(
                "ViceWaves club_video: erro ao ler {}: {e}",
                clips_manifest.display()
            ),
        ),
    }

    let mut tick_handle = ViseHandle::default();
    let mut event_handle = ViseHandle::default();
    let mut club_lights_event_handle = ViseHandle::default();

    if let Some(reg_tick) = host_ref.register_tick {
        let rc = reg_tick(host_ref.ctx, on_tick, std::ptr::null_mut(), &mut tick_handle);
        if rc != VISE_OK {
            host_ref.log_msg(
                VISE_LOG_WARN,
                &format!("ViceWaves: host recusou register_tick (rc={rc}); plugin nao carregado."),
            );
            return VISE_ERR_INTERNAL;
        }
    }

    // Start the audio thread only after registration succeeded, so a failed init never
    // leaves an orphan thread running.
    let engine = AudioEngine::start(scripts_dir.clone(), stations_dir.clone(), poll_storage);

    {
        let mut guard = lock_state();
        *guard = Some(PluginState {
            host,
            has_events,
            poll_storage,
            tick_handle,
            event_handle,
            club_lights_event_handle,
            scripts_dir,
            stations_dir: stations_dir.clone(),
            engine,
            restarts: RestartLimiter::default(),
        });
    }

    // Subscribe after STATE exists, so an early event never finds an empty state.
    if has_events {
        let host13 = unsafe { &*(host as *const ViseHostApiV13) };
        if let Some(sub_ev) = host13.subscribe_event {
            let rc = sub_ev(
                host_ref.ctx,
                ViseStrView::from_str_borrowed(EVENT_CMD),
                on_cmd_event,
                std::ptr::null_mut(),
                &mut event_handle,
            );
            if rc != VISE_OK {
                host_ref.log_msg(
                    VISE_LOG_WARN,
                    &format!("ViceWaves: subscribe_event falhou (rc={rc}); comandos podem nao chegar."),
                );
            }
            if let Some(st) = lock_state().as_mut() {
                st.event_handle = event_handle;
            }
            let rc_cl = sub_ev(
                host_ref.ctx,
                ViseStrView::from_str_borrowed(EVENT_CLUB_LIGHTS),
                on_club_lights_event,
                std::ptr::null_mut(),
                &mut club_lights_event_handle,
            );
            if rc_cl == VISE_OK {
                if let Some(st) = lock_state().as_mut() {
                    st.club_lights_event_handle = club_lights_event_handle;
                }
            }
        }
    }

    if let Some(img) = host_ref.query_target_image() {
        match native_meta::install(img.base_address, img.image_size, img.coff_timestamp) {
            Ok(summary) => host_ref.log_msg(
                VISE_LOG_INFO,
                &format!(
                    "ViceWaves: metadados nativos + mute completo ativos (1.0.2.1 | {summary})"
                ),
            ),
            Err(reason) => host_ref.log_msg(
                VISE_LOG_WARN,
                &format!("ViceWaves: hook nativo de metadados desativado ({reason})"),
            ),
        }
    }

    #[cfg(windows)]
    moteis::start(queue_error);

    host_ref.log_msg(
        VISE_LOG_INFO,
        &format!(
            "ViceWaves Audio v{PLUGIN_VERSION} inicializado (ABI {}.{}, events={}) | pastas: {}",
            host_ref.abi_major,
            host_ref.abi_minor,
            has_events,
            stations_dir.display()
        ),
    );
    VISE_OK
}

#[no_mangle]
pub extern "C" fn vise_plugin_shutdown(host: *const ViseHostApiV11) {
    ffi_guard("vise_plugin_shutdown", (), || {
        native_meta::uninstall();
        mood::stop_energy_scan();
        let taken = lock_state().take();
        if let Some(mut st) = taken {
            if !host.is_null() {
                unsafe {
                    let h = &*host;
                    // Unhook callbacks FIRST so the host never calls into a half-torn-down plugin.
                    if st.has_events {
                        let h13 = &*(host as *const ViseHostApiV13);
                        if let Some(unsub) = h13.unsubscribe_event {
                            if st.event_handle.is_valid() {
                                let _ = unsub(h.ctx, st.event_handle);
                            }
                            if st.club_lights_event_handle.is_valid() {
                                let _ = unsub(h.ctx, st.club_lights_event_handle);
                            }
                        }
                    }
                    if let Some(unreg) = h.unregister_tick {
                        if st.tick_handle.is_valid() {
                            let _ = unreg(h.ctx, st.tick_handle);
                        }
                    }
                }
            }
            st.engine.shutdown();
            bridge::clear_bridge_module(&st.scripts_dir);
            if !host.is_null() {
                unsafe {
                    let h = &*host;
                    for line in drain_errors(MAX_QUEUED_ERRORS) {
                        h.log_msg(VISE_LOG_WARN, &line);
                    }
                    h.log_msg(VISE_LOG_INFO, "ViceWaves Audio encerrado com seguranca.");
                }
            }
        }
        // Drop our hook: this DLL's code may be unloaded right after shutdown returns.
        let _ = std::panic::take_hook();
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Tests below share the global error queue; run them one at a time.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    pub(crate) fn serial() -> MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner())
    }

    #[test]
    fn calibration_log_is_throttled_by_delta_and_time() {
        let t0 = Instant::now();
        assert!(calib_should_log(None, -6.0, t0), "first observation is logged");
        let last = Some((-6.0, t0));
        assert!(!calib_should_log(last, -6.8, t0 + Duration::from_secs(5)), "small change");
        assert!(!calib_should_log(last, -12.0, t0 + Duration::from_millis(500)), "too soon");
        assert!(calib_should_log(last, -12.0, t0 + Duration::from_secs(3)));
    }

    #[test]
    fn restart_limiter_allows_three_per_minute_then_recovers() {
        let mut lim = RestartLimiter::default();
        let t0 = Instant::now();
        assert!(lim.try_acquire(t0));
        assert!(lim.try_acquire(t0 + Duration::from_secs(1)));
        assert!(lim.try_acquire(t0 + Duration::from_secs(2)));
        assert!(!lim.try_acquire(t0 + Duration::from_secs(3)));
        assert!(lim.should_log_give_up());
        assert!(!lim.should_log_give_up(), "give-up warning must be logged only once");
        // After the first stamp leaves the 60s window, one restart is allowed again.
        assert!(lim.try_acquire(t0 + Duration::from_secs(61)));
    }

    #[test]
    fn ffi_guard_contains_panic_and_returns_default() {
        let _s = serial();
        let _ = drain_errors(usize::MAX);
        let r = ffi_guard("teste", -7, || -> i32 { panic!("boom") });
        assert_eq!(r, -7);
        let msgs = drain_errors(MAX_QUEUED_ERRORS);
        assert!(msgs.iter().any(|m| m.contains("teste")));
    }

    #[test]
    fn poisoned_state_lock_is_recovered() {
        let _ = std::thread::spawn(|| {
            let _g = STATE.lock().unwrap();
            panic!("poison STATE");
        })
        .join();
        assert!(STATE.is_poisoned());
        let g = lock_state();
        assert!(g.is_none());
        drop(g);
        assert!(!STATE.is_poisoned());
    }

    #[test]
    fn error_queue_is_bounded_and_dedups_repeats() {
        let _s = serial();
        let _ = drain_errors(usize::MAX);
        for _ in 0..5 {
            queue_error("repetida".into());
        }
        assert_eq!(drain_errors(usize::MAX), vec!["repetida".to_string()]);
        for _ in 0..5 {
            queue_error("igual".into());
        }
        for i in 0..(MAX_QUEUED_ERRORS + 10) {
            queue_error(format!("msg {i}"));
        }
        let all = drain_errors(usize::MAX);
        assert!(all.len() <= MAX_QUEUED_ERRORS);
        assert_eq!(all.iter().filter(|m| m.as_str() == "igual").count(), 0);
    }
}
