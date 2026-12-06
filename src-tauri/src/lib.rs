//! Burreau's desktop shell: a thin layer of Tauri commands over `burreau-core`.

mod commands;
mod settings;

use std::sync::Mutex;

use burreau_core::Vault;
use burreau_core::keys::OsKeychain;
use tauri::Manager;

pub struct AppState {
    pub vault: Vault,
    pub store: Mutex<Option<burreau_core::Store>>,
    pub settings_path: std::path::PathBuf,
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data = app.path().app_data_dir()?;
            let config = app.path().app_config_dir()?;
            // BURREAU_DATA_DIR lets development and tests use a separate notes folder.
            let notes_dir = std::env::var_os("BURREAU_DATA_DIR").map(Into::into).unwrap_or_else(|| data.join("notes"));
            app.manage(AppState {
                vault: Vault::new(notes_dir, OsKeychain),
                store: Mutex::new(None),
                settings_path: config.join("settings.json"),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_status,
            commands::create_vault,
            commands::unlock,
            commands::lock,
            commands::list_notes,
            commands::search,
            commands::get_note,
            commands::create_note,
            commands::update_body,
            commands::set_pinned,
            commands::reorder_pins,
            commands::trash_note,
            commands::restore_note,
            commands::delete_forever,
            commands::empty_trash,
            commands::trash_count,
            commands::tags,
            commands::add_tag,
            commands::remove_tag,
            commands::set_tag_colour,
            commands::export_note,
            commands::export_all,
            commands::import_paths,
            commands::set_protection,
            commands::recovery_key,
            settings::get_settings,
            settings::set_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Burreau");
}
