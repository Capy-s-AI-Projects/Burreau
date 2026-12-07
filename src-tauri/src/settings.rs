//! App settings that are not secret and are needed before unlocking (theme, font size). Stored
//! as JSON in the OS config folder, outside the encrypted database.

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::AppState;
use crate::commands::CmdError;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// "system", "light" or "dark".
    pub theme: String,
    /// Editor font size in px.
    pub font_size: u32,
    /// Whether the note list is collapsed (distraction-free writing).
    pub list_collapsed: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            font_size: 16,
            list_collapsed: false,
        }
    }
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    std::fs::read(&state.settings_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

#[tauri::command]
pub fn set_settings(
    state: State<'_, AppState>,
    mut settings: Settings,
) -> Result<Settings, CmdError> {
    if !["system", "light", "dark"].contains(&settings.theme.as_str()) {
        settings.theme = "system".into();
    }
    settings.font_size = settings.font_size.clamp(12, 28);
    if let Some(dir) = state.settings_path.parent() {
        std::fs::create_dir_all(dir).map_err(anyhow::Error::from)?;
    }
    let tmp = state.settings_path.with_extension("json.tmp");
    std::fs::write(
        &tmp,
        serde_json::to_vec_pretty(&settings).map_err(anyhow::Error::from)?,
    )
    .map_err(anyhow::Error::from)?;
    std::fs::rename(&tmp, &state.settings_path).map_err(anyhow::Error::from)?;
    Ok(settings)
}
