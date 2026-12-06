//! Opens one window, then (after SPIKE_CLOSE_AFTER seconds, default 8) destroys it and keeps
//! running with only a tray icon, as Burreau's background mode will. Prints the PID and phases.

use std::time::Duration;

use tauri::{Manager, RunEvent, tray::TrayIconBuilder};

fn main() {
    let close_after: u64 = std::env::var("SPIKE_CLOSE_AFTER").ok().and_then(|s| s.parse().ok()).unwrap_or(8);
    println!("pid {}", std::process::id());

    let app = tauri::Builder::default()
        .setup(move |app| {
            let icon = app.default_window_icon().unwrap().clone();
            TrayIconBuilder::new().icon(icon).tooltip("Burreau spike").build(app)?;
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(close_after));
                if let Some(w) = handle.get_webview_window("main") {
                    println!("closing window");
                    w.destroy().unwrap();
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("building the app");

    app.run(|_, event| {
        if let RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() {
                println!("window gone, staying in the tray");
                api.prevent_exit();
            }
        }
    });
}
