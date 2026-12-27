#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use oxylayer_app::OxyLayerApp;

fn main() -> eframe::Result<()> {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--version")) {
        println!("OxyLayer {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    // Graceful graphics driver fallback for WSL2 / virtualized Linux environments
    #[cfg(target_os = "linux")]
    {
        let is_wsl = std::fs::read_to_string("/proc/version")
            .map(|v| v.to_lowercase().contains("microsoft"))
            .unwrap_or(false);

        if is_wsl {
            if std::env::var("LIBGL_ALWAYS_SOFTWARE").is_err() {
                std::env::set_var("LIBGL_ALWAYS_SOFTWARE", "1");
            }
            if std::env::var("GALLIUM_DRIVER").is_err() {
                std::env::set_var("GALLIUM_DRIVER", "llvmpipe");
            }
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 840.0])
            .with_min_inner_size([900.0, 600.0])
            .with_title("OxyLayer"),
        ..Default::default()
    };

    eframe::run_native(
        "oxylayer",
        options,
        Box::new(|creation| Ok(Box::new(OxyLayerApp::standalone(creation)))),
    )
}
