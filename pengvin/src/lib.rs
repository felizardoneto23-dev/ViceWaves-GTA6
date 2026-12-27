use std::ffi::c_void;
use std::path::Path;

use pengvin_mod::{Host, LogLevel, NativeMod, declare_mod};
use vise_bridge::ViseBridgeMod;

unsafe extern "C" fn vise_init_entry(host: *const c_void, info: *mut c_void) -> i32 {
    vicewaves_audio::vise_plugin_init(
        host as *const vicewaves_audio::vise_abi::ViseHostApiV11,
        info as *mut vicewaves_audio::vise_abi::VisePluginInfoV1,
    )
}

unsafe extern "C" fn vise_shutdown_entry(host: *const c_void) {
    vicewaves_audio::vise_plugin_shutdown(
        host as *const vicewaves_audio::vise_abi::ViseHostApiV11,
    );
}

struct ViceWavesPengvinMod {
    inner: ViseBridgeMod,
}

impl NativeMod for ViceWavesPengvinMod {
    fn init(host: Host) -> Result<Self, String> {
        let mod_dir = host.mod_dir();
        if !mod_dir.is_empty() {
            let stations_dir = Path::new(mod_dir).join("scripts").join("vicewaves_stations");
            // SAFETY: PengVIn invokes NativeMod::init serially on the main loader thread pre-boot.
            unsafe {
                std::env::set_var("VICEWAVES_STATIONS_DIR", &stations_dir);
            }
            host.log(
                LogLevel::Info,
                &format!("ViceWaves: VICEWAVES_STATIONS_DIR={}", stations_dir.display()),
            );
        }

        Ok(Self {
            inner: ViseBridgeMod::build(
                host,
                "vicewaves",
                Some(vise_init_entry),
                Some(vise_shutdown_entry),
                Some("scripts"),
                None,
            ),
        })
    }

    fn register(&self, _host: Host) -> Result<(), String> {
        self.inner.register_bridge();
        Ok(())
    }

    fn shutdown(&self) {
        self.inner.shutdown_bridge();
    }
}

declare_mod!(ViceWavesPengvinMod);
