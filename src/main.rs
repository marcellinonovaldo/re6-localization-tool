#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod gmd_core;
mod i18n;
mod qa;
mod state;
mod theme;
mod ui;

use eframe::egui;
use ui::StudioApp;

fn install_crash_logger() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("RE6 Localization Tool crash:\n{info}\n");
        let exe_log = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("re6-localization-tool-crash.log")));
        let wrote_exe_dir = exe_log
            .as_ref()
            .is_some_and(|path| std::fs::write(path, &msg).is_ok());
        if !wrote_exe_dir {
            let fallback = std::env::temp_dir().join("re6-localization-tool-crash.log");
            let _ = std::fs::write(fallback, &msg);
        }
    }));
}

fn main() -> eframe::Result<()> {
    install_crash_logger();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RE6 Localization Tool")
            .with_inner_size([1360.0, 840.0])
            .with_min_inner_size([960.0, 620.0]),
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "RE6 Localization Tool",
        options,
        Box::new(|cc| Ok(Box::new(StudioApp::new(cc)))),
    )
}
