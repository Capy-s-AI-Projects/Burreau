//! The commands the UI may call. Each is a thin wrapper over `burreau-core`; errors reach the UI
//! as `{ kind, message }` so it can react to the ones it knows (a wrong passphrase, say).

use std::path::PathBuf;

use burreau_core::{
    DateField, Error, Hit, ImportReport, ListFilter, Mesh, Mode, Note, NoteSummary, ParsedQuery,
    Protection, SearchQuery, Store, TagColour, TagInfo, Unlock,
};
use serde::{Deserialize, Serialize};
use tauri::State;
use zeroize::Zeroizing;

use crate::AppState;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CmdError {
    /// wrongKey, wrongPassphrase, wrongRecoveryKey, keyMissing, notFound, locked or other.
    kind: &'static str,
    message: String,
}

impl From<anyhow::Error> for CmdError {
    fn from(e: anyhow::Error) -> Self {
        let kind = match e.downcast_ref::<Error>() {
            Some(Error::WrongKey) => "wrongKey",
            Some(Error::WrongPassphrase) => "wrongPassphrase",
            Some(Error::WrongRecoveryKey) => "wrongRecoveryKey",
            Some(Error::KeyMissing) => "keyMissing",
            Some(Error::NotFound) => "notFound",
            None => "other",
        };
        Self {
            kind,
            message: format!("{e:#}"),
        }
    }
}

impl CmdError {
    fn locked() -> Self {
        Self {
            kind: "locked",
            message: "the notes are locked".into(),
        }
    }
}

type Res<T> = Result<T, CmdError>;

fn with_store<T>(state: &AppState, f: impl FnOnce(&mut Store) -> anyhow::Result<T>) -> Res<T> {
    let mut guard = state.store.lock().unwrap_or_else(|p| p.into_inner());
    let store = guard.as_mut().ok_or_else(CmdError::locked)?;
    Ok(f(store)?)
}

/// Housekeeping after unlocking: empty old Trash, thin old history, embed what is pending.
/// Failures are not fatal.
pub(crate) fn opened(state: &AppState, mut store: Store) {
    let _ = store.purge_old_trash();
    let _ = store.thin_versions();
    *state.store.lock().unwrap_or_else(|p| p.into_inner()) = Some(store);
    state.meaning.changed_now();
}

/// Like [`with_store`], for changes to note text: they are embedded once the user pauses.
fn changing<T>(state: &AppState, f: impl FnOnce(&mut Store) -> anyhow::Result<T>) -> Res<T> {
    let out = with_store(state, f)?;
    state.meaning.changed();
    Ok(out)
}

// ---- vault ----------------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
    /// "none" (first run), "keychain" or "passphrase".
    vault: &'static str,
    unlocked: bool,
    version: &'static str,
    /// Whether the embedding model is there (meaning search and related notes).
    meaning: bool,
}

#[tauri::command(async)]
pub fn app_status(state: State<'_, AppState>) -> Res<AppStatus> {
    let vault = if !state.vault.exists() {
        "none"
    } else {
        match state.vault.mode()? {
            Mode::Keychain => "keychain",
            Mode::Passphrase => "passphrase",
        }
    };
    let unlocked = state
        .store
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .is_some();
    Ok(AppStatus {
        vault,
        unlocked,
        version: env!("CARGO_PKG_VERSION"),
        meaning: state.meaning.available(),
    })
}

fn protection(passphrase: Option<String>) -> Protection {
    match passphrase.filter(|p| !p.is_empty()) {
        Some(p) => Protection::Passphrase(Zeroizing::new(p)),
        None => Protection::Keychain,
    }
}

/// First run. Returns the recovery key, to be shown once.
#[tauri::command(async)]
pub fn create_vault(state: State<'_, AppState>, passphrase: Option<String>) -> Res<String> {
    let (store, key) = state.vault.create(protection(passphrase))?;
    opened(&state, store);
    Ok(key.to_recovery_string())
}

#[derive(Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "method"
)]
pub enum UnlockArgs {
    Keychain,
    Passphrase {
        passphrase: String,
    },
    /// After losing the passphrase or the keychain entry. Sets up new protection: the new
    /// passphrase if given, the keychain otherwise.
    RecoveryKey {
        recovery_key: String,
        new_passphrase: Option<String>,
    },
}

#[tauri::command(async)]
pub fn unlock(state: State<'_, AppState>, args: UnlockArgs) -> Res<()> {
    let store = match args {
        UnlockArgs::Keychain => state.vault.open(Unlock::Keychain)?,
        UnlockArgs::Passphrase { passphrase } => {
            let p = Zeroizing::new(passphrase);
            state.vault.open(Unlock::Passphrase(&p))?
        }
        UnlockArgs::RecoveryKey {
            recovery_key,
            new_passphrase,
        } => {
            let r = Zeroizing::new(recovery_key);
            let key = state.vault.key(Unlock::RecoveryKey(&r))?;
            state
                .vault
                .set_protection(&key, protection(new_passphrase))?;
            Store::open(&state.vault.db_path(), &key)?
        }
    };
    opened(&state, store);
    Ok(())
}

/// Closes the database; the key leaves memory with it.
#[tauri::command(async)]
pub fn lock(state: State<'_, AppState>) -> Res<()> {
    *state.store.lock().unwrap_or_else(|p| p.into_inner()) = None;
    Ok(())
}

/// The key, after checking who is asking: the passphrase in passphrase mode, the keychain
/// otherwise.
fn reauth(state: &AppState, current_passphrase: Option<String>) -> Res<burreau_core::keys::DbKey> {
    Ok(match state.vault.mode()? {
        Mode::Passphrase => {
            let p = Zeroizing::new(current_passphrase.unwrap_or_default());
            state.vault.key(Unlock::Passphrase(&p))?
        }
        Mode::Keychain => state.vault.key(Unlock::Keychain)?,
    })
}

/// Switches to a passphrase (or changes it), or back to the keychain (`passphrase` empty).
#[tauri::command(async)]
pub fn set_protection(
    state: State<'_, AppState>,
    passphrase: Option<String>,
    current_passphrase: Option<String>,
) -> Res<()> {
    let key = reauth(&state, current_passphrase)?;
    state.vault.set_protection(&key, protection(passphrase))?;
    Ok(())
}

#[tauri::command(async)]
pub fn recovery_key(state: State<'_, AppState>, current_passphrase: Option<String>) -> Res<String> {
    Ok(reauth(&state, current_passphrase)?.to_recovery_string())
}

// ---- notes ----------------------------------------------------------------------------------

#[tauri::command(async)]
pub fn list_notes(state: State<'_, AppState>, filter: ListFilter) -> Res<Vec<NoteSummary>> {
    with_store(&state, |s| s.list(&filter))
}

/// Word and meaning search. The model is fetched before taking the store, so loading it (once,
/// about a tenth of a second) doesn't hold up the indexer.
#[tauri::command(async)]
pub fn search(state: State<'_, AppState>, query: SearchQuery) -> Res<Vec<Hit>> {
    let emb = state.meaning.get();
    with_store(&state, |s| s.search_hybrid(&query, emb.as_deref()))
}

/// Splits a date phrase off the search text ("zoo last summer" → "zoo" + Jun–Aug).
#[tauri::command(async)]
pub fn parse_query(text: String) -> ParsedQuery {
    burreau_core::parse_query(&text, burreau_core::now_ms())
}

/// Up to three notes close in meaning to this one.
#[tauri::command(async)]
pub fn related(state: State<'_, AppState>, id: String) -> Res<Vec<Hit>> {
    with_store(&state, |s| s.related(&id, 3))
}

/// Notes per day for the calendar.
#[tauri::command(async)]
pub fn day_counts(
    state: State<'_, AppState>,
    field: DateField,
    start: i64,
    end: i64,
) -> Res<Vec<(String, u32)>> {
    with_store(&state, |s| s.day_counts(field, start, end))
}

#[tauri::command(async)]
pub fn mesh(state: State<'_, AppState>) -> Res<Mesh> {
    let mesh = with_store(&state, |s| s.mesh());
    crate::meaning::release_memory(); // the layout's working memory
    mesh
}

#[tauri::command(async)]
pub fn get_note(state: State<'_, AppState>, id: String) -> Res<Option<Note>> {
    with_store(&state, |s| s.get(&id))
}

#[tauri::command(async)]
pub fn create_note(state: State<'_, AppState>, body: String) -> Res<Note> {
    changing(&state, |s| s.create_note(&body))
}

#[tauri::command(async)]
pub fn update_body(state: State<'_, AppState>, id: String, body: String) -> Res<Note> {
    changing(&state, |s| s.update_body(&id, &body))
}

#[tauri::command(async)]
pub fn set_pinned(state: State<'_, AppState>, id: String, pinned: bool) -> Res<()> {
    with_store(&state, |s| s.set_pinned(&id, pinned))
}

#[tauri::command(async)]
pub fn reorder_pins(state: State<'_, AppState>, ids: Vec<String>) -> Res<()> {
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    with_store(&state, |s| s.reorder_pins(&ids))
}

#[tauri::command(async)]
pub fn trash_note(state: State<'_, AppState>, id: String) -> Res<()> {
    with_store(&state, |s| s.trash(&id))
}

#[tauri::command(async)]
pub fn restore_note(state: State<'_, AppState>, id: String) -> Res<()> {
    changing(&state, |s| s.restore(&id))
}

#[tauri::command(async)]
pub fn delete_forever(state: State<'_, AppState>, id: String) -> Res<()> {
    with_store(&state, |s| s.delete_forever(&id))
}

#[tauri::command(async)]
pub fn empty_trash(state: State<'_, AppState>) -> Res<usize> {
    with_store(&state, |s| s.empty_trash())
}

#[tauri::command(async)]
pub fn trash_count(state: State<'_, AppState>) -> Res<usize> {
    with_store(&state, |s| s.trash_count())
}

// ---- tags -----------------------------------------------------------------------------------

#[tauri::command(async)]
pub fn tags(state: State<'_, AppState>) -> Res<Vec<TagInfo>> {
    with_store(&state, |s| s.tags())
}

#[tauri::command(async)]
pub fn add_tag(state: State<'_, AppState>, id: String, name: String) -> Res<Option<String>> {
    with_store(&state, |s| s.add_tag(&id, &name))
}

#[tauri::command(async)]
pub fn remove_tag(state: State<'_, AppState>, id: String, name: String) -> Res<bool> {
    with_store(&state, |s| s.remove_tag(&id, &name))
}

#[tauri::command(async)]
pub fn set_tag_colour(
    state: State<'_, AppState>,
    name: String,
    colour: Option<TagColour>,
) -> Res<()> {
    with_store(&state, |s| s.set_tag_colour(&name, colour))
}

// ---- files ----------------------------------------------------------------------------------

/// Writes one note as Markdown to `path` (chosen by the user in a save dialog).
#[tauri::command(async)]
pub fn export_note(state: State<'_, AppState>, id: String, path: PathBuf) -> Res<()> {
    let (_, markdown) = with_store(&state, |s| s.export_note(&id))?;
    std::fs::write(&path, markdown).map_err(anyhow::Error::from)?;
    Ok(())
}

#[tauri::command(async)]
pub fn export_all(state: State<'_, AppState>, path: PathBuf) -> Res<usize> {
    with_store(&state, |s| s.export_all(&path))
}

#[tauri::command(async)]
pub fn import_paths(state: State<'_, AppState>, paths: Vec<PathBuf>) -> Res<ImportReport> {
    changing(&state, |s| {
        let mut total = ImportReport::default();
        for p in &paths {
            let r = s.import_path(p)?;
            total.imported += r.imported;
            total.skipped.extend(r.skipped);
        }
        Ok(total)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shapes the UI sends (src/lib/types.ts, UnlockArgs).
    #[test]
    fn unlock_args_match_the_ui() {
        let parse = |s: &str| serde_json::from_str::<UnlockArgs>(s).unwrap();
        assert!(matches!(
            parse(r#"{"method":"keychain"}"#),
            UnlockArgs::Keychain
        ));
        assert!(matches!(
            parse(r#"{"method":"passphrase","passphrase":"x"}"#),
            UnlockArgs::Passphrase { .. }
        ));
        let r = parse(r#"{"method":"recoveryKey","recoveryKey":"AB","newPassphrase":null}"#);
        assert!(
            matches!(r, UnlockArgs::RecoveryKey { recovery_key, new_passphrase: None } if recovery_key == "AB")
        );
    }
}
