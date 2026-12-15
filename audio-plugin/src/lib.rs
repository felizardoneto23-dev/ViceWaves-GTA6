//! ViceWaves Audio Engine — VISE Core ABI 1.1+ plugin (`plugins/vicewaves_audio.asi`).
//! Works on VISE v0.4.0 (ABI 1.1 via double-buffered shared memory + `.data/vicewaves.json`)
//! and automatically uses the host JSON event bus on VISE ABI 1.3+.

pub mod bridge;
pub mod native_meta;
pub mod player;
pub mod stations;
pub mod ui_render;
pub mod vise_abi;

use player::{AudioEngine, PlayerCmd};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Mutex;
use vise_abi::{
    ViseHandle, ViseHostApiV11, ViseHostApiV13, VisePluginInfoV1, ViseStrView, VISE_ABI_MAJOR,
    VISE_ABI_MINOR_MIN, VISE_ERR_ABI_MISMATCH, VISE_ERR_INTERNAL, VISE_ERR_INVALID_ARG,
    VISE_EVENT_EMIT_DEFERRED, VISE_EVENT_EMIT_EXCLUDE_SELF, VISE_LOG_INFO, VISE_LOG_WARN, VISE_OK,
};

const PLUGIN_NAME: &[u8] = b"ViceWaves Audio";
const PLUGIN_VERSION: &[u8] = b"0.4.1";
const PLUGIN_AUTHOR: &[u8] = b"ViceWaves";

const EVENT_CMD: &str = "vicewaves:cmd";
const EVENT_STATE: &str = "vicewaves:state";

struct PluginState {
    host: *const ViseHostApiV11,
    has_events: bool,
    poll_storage: bool,
    tick_handle: ViseHandle,
    event_handle: ViseHandle,
    scripts_dir: PathBuf,
    stations_dir: PathBuf,
    engine: AudioEngine,
}

unsafe impl Send for PluginState {}

static STATE: Mutex<Option<PluginState>> = Mutex::new(None);

extern "C" fn on_cmd_event(_user: *mut c_void, _name: ViseStrView, payload_json: ViseStrView) {
    let raw = unsafe { payload_json.as_str() };
    if raw.is_empty() {
        return;
    }
    match serde_json::from_str::<PlayerCmd>(raw) {
        Ok(cmd) => {
            if let Ok(mut guard) = STATE.lock() {
                if let Some(st) = guard.as_mut() {
                    if !st.engine.send(cmd) {
                        unsafe {
                            if !st.host.is_null() {
                                (*st.host).log_msg(
                                    VISE_LOG_WARN,
                                    "ViceWaves: motor de audio reiniciado automaticamente apos falha.",
                                );
                            }
                        }
                        st.engine = AudioEngine::start(
                            st.scripts_dir.clone(),
                            st.stations_dir.clone(),
                            st.poll_storage,
                        );
                        if let Ok(retry_cmd) = serde_json::from_str::<PlayerCmd>(raw) {
                            let _ = st.engine.send(retry_cmd);
                        }
                    }
                }
            }
        }
        Err(e) => {
            if let Ok(guard) = STATE.lock() {
                if let Some(st) = guard.as_ref() {
                    unsafe {
                        (*st.host).log_msg(
                            VISE_LOG_WARN,
                            &format!("ViceWaves: comando JSON invalido: {e}"),
                        );
                    }
                }
            }
        }
    }
}

extern "C" fn on_tick(_user: *mut c_void, _dt_seconds: f64) {
    let (host_ptr, has_events, latest_json) = {
        let Ok(guard) = STATE.lock() else {
            return;
        };
        let Some(st) = guard.as_ref() else {
            return;
        };
        (st.host, st.has_events, st.engine.poll_latest_state())
    };

    if has_events {
        if let Some(json) = latest_json {
            if !host_ptr.is_null() {
                unsafe {
                    let host13 = &*(host_ptr as *const ViseHostApiV13);
                    if let Some(emit) = host13.emit_event {
                        emit(
                            host13.v11.ctx,
                            ViseStrView::from_str_borrowed(EVENT_STATE),
                            ViseStrView::from_str_borrowed(&json),
                            VISE_EVENT_EMIT_DEFERRED | VISE_EVENT_EMIT_EXCLUDE_SELF,
                        );
                    }
                }
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn vise_plugin_init(
    host: *const ViseHostApiV11,
    info: *mut VisePluginInfoV1,
) -> i32 {
    if host.is_null() || info.is_null() {
        return VISE_ERR_INVALID_ARG;
    }
    let host_ref = unsafe { &*host };
    if !host_ref.is_compatible() {
        return VISE_ERR_ABI_MISMATCH;
    }

    unsafe {
        let out = &mut *info;
        out.size = std::mem::size_of::<VisePluginInfoV1>() as u32;
        out.abi_major = VISE_ABI_MAJOR;
        out.abi_minor = VISE_ABI_MINOR_MIN;
        out.name = ViseStrView::from_bytes(PLUGIN_NAME);
        out.version = ViseStrView::from_bytes(PLUGIN_VERSION);
        out.author = ViseStrView::from_bytes(PLUGIN_AUTHOR);
    }

    let stations_dir = stations::resolve_stations_dir();
    let scripts_dir = stations_dir
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("scripts"));
    let _ = std::fs::create_dir_all(&stations_dir);

    if let Err(e) = bridge::write_bridge_module(&scripts_dir) {
        host_ref.log_msg(
            VISE_LOG_WARN,
            &format!("ViceWaves: aviso ao gravar vicewaves_bridge.luau: {e}"),
        );
    }

    let has_events = host_ref.has_event_bus();
    let poll_storage = !has_events;
    let engine = AudioEngine::start(scripts_dir.clone(), stations_dir.clone(), poll_storage);
    let mut tick_handle = ViseHandle::default();
    let mut event_handle = ViseHandle::default();

    if let Some(reg_tick) = host_ref.register_tick {
        let rc = reg_tick(host_ref.ctx, on_tick, std::ptr::null_mut(), &mut tick_handle);
        if rc != VISE_OK {
            return VISE_ERR_INTERNAL;
        }
    }

    if has_events {
        let host13 = unsafe { &*(host as *const ViseHostApiV13) };
        if let Some(sub_ev) = host13.subscribe_event {
            let _ = sub_ev(
                host_ref.ctx,
                ViseStrView::from_str_borrowed(EVENT_CMD),
                on_cmd_event,
                std::ptr::null_mut(),
                &mut event_handle,
            );
        }
    }

    if let Ok(mut guard) = STATE.lock() {
        *guard = Some(PluginState {
            host,
            has_events,
            poll_storage,
            tick_handle,
            event_handle,
            scripts_dir,
            stations_dir: stations_dir.clone(),
            engine,
        });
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

    host_ref.log_msg(
        VISE_LOG_INFO,
        &format!(
            "ViceWaves Audio v0.4.1 inicializado (ABI {}.{}, events={}) | pastas: {}",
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
    native_meta::uninstall();
    let taken = STATE.lock().ok().and_then(|mut g| g.take());
    if let Some(mut st) = taken {
        st.engine.shutdown();
        bridge::clear_bridge_module(&st.scripts_dir);
        if !host.is_null() {
            unsafe {
                let h = &*host;
                if st.has_events && st.event_handle.is_valid() {
                    let h13 = &*(host as *const ViseHostApiV13);
                    if let Some(unsub) = h13.unsubscribe_event {
                        let _ = unsub(h.ctx, st.event_handle);
                    }
                }
                if let Some(unreg) = h.unregister_tick {
                    if st.tick_handle.is_valid() {
                        let _ = unreg(h.ctx, st.tick_handle);
                    }
                }
                h.log_msg(VISE_LOG_INFO, "ViceWaves Audio encerrado com seguranca.");
            }
        }
    }
}
