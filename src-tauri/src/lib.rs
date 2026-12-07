//! Burreau's desktop shell: a thin layer of Tauri commands over `burreau-core`.

mod commands;
mod meaning;
mod settings;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use burreau_core::Vault;
use burreau_core::embed::APP_MODEL;
use burreau_core::keys::OsKeychain;
use tauri::Manager;

/// On macOS, mimalloc instead of the system allocator: it hands freed memory back to the OS when
/// asked ([`meaning::release_memory`]). The macOS allocator keeps freed large blocks, so loading
/// the embedding model once would cost the app ~45 MB for the rest of its life, unloaded or not.
/// (glibc and Windows return large freed blocks themselves.)
#[cfg(target_os = "macos")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

pub struct AppState {
    pub vault: Vault,
    pub store: Mutex<Option<burreau_core::Store>>,
    pub settings_path: PathBuf,
    pub meaning: Arc<meaning::Meaning>,
}

/// Where the embedding model is: BURREAU_MODEL_DIR, else bundled with the app, else (development
/// builds) the repository's models folder.
fn model_dir(app: &tauri::App) -> Option<PathBuf> {
    let has = |d: &PathBuf| d.join("model.safetensors").is_file();
    let candidates = [
        std::env::var_os("BURREAU_MODEL_DIR").map(PathBuf::from),
        app.path().resource_dir().ok().map(|d| d.join("model")),
        cfg!(debug_assertions).then(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../models")
                .join(APP_MODEL)
        }),
    ];
    candidates.into_iter().flatten().find(has)
}

/// Log lines go to stderr when BURREAU_LOG is set (no log files: notes stay private).
struct StderrLog;

impl log::Log for StderrLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.target().starts_with("burreau")
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("[{}] {}", r.level(), r.args());
        }
    }
    fn flush(&self) {}
}

/// Debug builds only: opens a passphrase notes folder from BURREAU_DEV_PASSPHRASE, so the app can
/// be tried and measured with a test folder (see crates/core/examples/dev_vault.rs) without typing.
#[cfg(debug_assertions)]
fn dev_unlock(state: &AppState) {
    let Ok(pass) = std::env::var("BURREAU_DEV_PASSPHRASE") else {
        return;
    };
    match state.vault.open(burreau_core::Unlock::Passphrase(&pass)) {
        Ok(store) => commands::opened(state, store),
        Err(e) => log::error!("BURREAU_DEV_PASSPHRASE didn't open the notes: {e:#}"),
    }
}

#[cfg(not(debug_assertions))]
fn dev_unlock(_: &AppState) {}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            if std::env::var_os("BURREAU_LOG").is_some() {
                let _ = log::set_logger(&StderrLog)
                    .map(|()| log::set_max_level(log::LevelFilter::Info));
            }
            let data = app.path().app_data_dir()?;
            let config = app.path().app_config_dir()?;
            // BURREAU_DATA_DIR lets development and tests use a separate notes folder.
            let notes_dir = std::env::var_os("BURREAU_DATA_DIR")
                .map(Into::into)
                .unwrap_or_else(|| data.join("notes"));
            let dir = model_dir(app);
            log::info!(
                "embedding model: {}",
                dir.as_ref()
                    .map_or("none found".into(), |d| d.display().to_string())
            );
            let meaning = Arc::new(meaning::Meaning::new(dir));
            meaning::Meaning::spawn(app.handle().clone(), meaning.clone());
            app.manage(AppState {
                vault: Vault::new(notes_dir, OsKeychain),
                store: Mutex::new(None),
                settings_path: config.join("settings.json"),
                meaning,
            });
            dev_unlock(&app.state::<AppState>());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_status,
            commands::create_vault,
            commands::unlock,
            commands::lock,
            commands::list_notes,
            commands::search,
            commands::parse_query,
            commands::related,
            commands::day_counts,
            commands::mesh,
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
