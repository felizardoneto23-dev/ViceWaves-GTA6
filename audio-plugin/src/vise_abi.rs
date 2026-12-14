//! Minimal, exact Rust FFI bindings for VISE Core C ABI 1.1+ (`sdk/include/vise.h`),
//! with optional runtime detection of ABI 1.3 event bus.

use std::ffi::c_void;

pub const VISE_ABI_MAJOR: u16 = 1;
pub const VISE_ABI_MINOR_MIN: u16 = 1;

pub const VISE_OK: i32 = 0;
pub const VISE_ERR_INVALID_ARG: i32 = 1;
pub const VISE_ERR_ABI_MISMATCH: i32 = 2;
pub const VISE_ERR_INTERNAL: i32 = 8;

pub const VISE_LOG_INFO: i32 = 2;
pub const VISE_LOG_WARN: i32 = 3;

pub const VISE_EVENT_EMIT_DEFERRED: u32 = 1 << 0;
pub const VISE_EVENT_EMIT_EXCLUDE_SELF: u32 = 1 << 1;

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ViseStrView {
    pub data: *const u8,
    pub len: usize,
}

impl ViseStrView {
    pub const fn from_bytes(bytes: &'static [u8]) -> Self {
        Self {
            data: bytes.as_ptr(),
            len: bytes.len(),
        }
    }

    pub fn from_str_borrowed(s: &str) -> Self {
        Self {
            data: s.as_ptr(),
            len: s.len(),
        }
    }

    pub unsafe fn as_str<'a>(self) -> &'a str {
        if self.data.is_null() || self.len == 0 {
            return "";
        }
        let slice = std::slice::from_raw_parts(self.data, self.len);
        std::str::from_utf8(slice).unwrap_or("")
    }
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct ViseHandle {
    pub id: u32,
    pub generation: u32,
}

impl ViseHandle {
    pub fn is_valid(self) -> bool {
        self.id != 0
    }
}

pub type ViseTickFn = extern "C" fn(user: *mut c_void, dt_seconds: f64);
pub type ViseUiFn = extern "C" fn(user: *mut c_void);
pub type ViseEventFn =
    extern "C" fn(user: *mut c_void, name: ViseStrView, payload_json: ViseStrView);

/// Exact `vise_host_api_v1` layout for VISE Core ABI 1.1 (used by VISE v0.4.0).
#[repr(C)]
pub struct ViseHostApiV11 {
    pub size: u32,
    pub abi_major: u16,
    pub abi_minor: u16,
    pub ctx: *mut c_void,

    pub log: Option<extern "C" fn(ctx: *mut c_void, level: i32, message: ViseStrView)>,
    pub register_tick: Option<
        extern "C" fn(
            ctx: *mut c_void,
            fn_cb: ViseTickFn,
            user: *mut c_void,
            out_handle: *mut ViseHandle,
        ) -> i32,
    >,
    pub unregister_tick: Option<extern "C" fn(ctx: *mut c_void, handle: ViseHandle) -> i32>,
    pub query_capability: Option<
        extern "C" fn(ctx: *mut c_void, name: ViseStrView, out_present: *mut i32) -> i32,
    >,
    pub register_ui: Option<
        extern "C" fn(
            ctx: *mut c_void,
            tab_name: ViseStrView,
            fn_cb: ViseUiFn,
            user: *mut c_void,
            out_handle: *mut ViseHandle,
        ) -> i32,
    >,
    pub unregister_ui: Option<extern "C" fn(ctx: *mut c_void, handle: ViseHandle) -> i32>,

    // ABI 1.1
    pub invoke_native: Option<extern "C" fn(*mut c_void, u64, *mut c_void) -> i32>,
    pub invoke_interface: Option<extern "C" fn(*mut c_void, u32, u32, *mut c_void) -> i32>,
    pub resolve_native_name:
        Option<extern "C" fn(*mut c_void, ViseStrView, *mut u64) -> i32>,
}

/// Extended `vise_host_api_v1` layout for VISE Core ABI 1.3+ (includes event bus).
#[repr(C)]
pub struct ViseHostApiV13 {
    pub v11: ViseHostApiV11,
    // ABI 1.2
    pub is_menu_open: Option<extern "C" fn(*mut c_void, *mut i32) -> i32>,
    pub target_image: Option<extern "C" fn(*mut c_void, *mut c_void) -> i32>,
    // ABI 1.3
    pub subscribe_event: Option<
        extern "C" fn(
            ctx: *mut c_void,
            name: ViseStrView,
            fn_cb: ViseEventFn,
            user: *mut c_void,
            out_handle: *mut ViseHandle,
        ) -> i32,
    >,
    pub unsubscribe_event: Option<extern "C" fn(ctx: *mut c_void, handle: ViseHandle) -> i32>,
    pub emit_event: Option<
        extern "C" fn(
            ctx: *mut c_void,
            name: ViseStrView,
            payload_json: ViseStrView,
            flags: u32,
        ) -> i32,
    >,
}

#[repr(C)]
pub struct ViseTargetImageInfoV1 {
    pub size: u32,
    pub coff_timestamp: u32,
    pub base_address: u64,
    pub image_size: u64,
    pub build: ViseStrView,
}

impl Default for ViseTargetImageInfoV1 {
    fn default() -> Self {
        Self {
            size: std::mem::size_of::<Self>() as u32,
            coff_timestamp: 0,
            base_address: 0,
            image_size: 0,
            build: ViseStrView {
                data: std::ptr::null(),
                len: 0,
            },
        }
    }
}

#[repr(C)]
pub struct VisePluginInfoV1 {
    pub size: u32,
    pub abi_major: u16,
    pub abi_minor: u16,
    pub name: ViseStrView,
    pub version: ViseStrView,
    pub author: ViseStrView,
}

impl ViseHostApiV11 {
    pub fn is_compatible(&self) -> bool {
        self.abi_major == VISE_ABI_MAJOR
            && self.abi_minor >= VISE_ABI_MINOR_MIN
            && (self.size as usize) >= std::mem::size_of::<Self>()
    }

    pub fn has_event_bus(&self) -> bool {
        self.abi_minor >= 3 && (self.size as usize) >= std::mem::size_of::<ViseHostApiV13>()
    }

    pub fn query_target_image(&self) -> Option<ViseTargetImageInfoV1> {
        if self.abi_minor < 2 {
            return None;
        }
        let min_size = std::mem::size_of::<ViseHostApiV11>() + std::mem::size_of::<usize>() * 2;
        if (self.size as usize) < min_size {
            return None;
        }
        let host13 = unsafe { &*(self as *const ViseHostApiV11 as *const ViseHostApiV13) };
        let f = host13.target_image?;
        let mut info = ViseTargetImageInfoV1::default();
        let rc = f(self.ctx, &mut info as *mut ViseTargetImageInfoV1 as *mut c_void);
        if rc == VISE_OK && info.base_address != 0 {
            Some(info)
        } else {
            None
        }
    }

    pub fn log_msg(&self, level: i32, msg: &str) {
        if let Some(f) = self.log {
            f(self.ctx, level, ViseStrView::from_str_borrowed(msg));
        }
    }
}
