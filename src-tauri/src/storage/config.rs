use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::state::{default_providers, OrionPreferences, ProviderConfig};

const CONFIG_FILE_NAME: &str = "orion_settings.json";

/// Non-secret persisted settings. API keys are NEVER stored here.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedConfig {
    pub preferences: OrionPreferences,
    pub providers: Vec<ProviderConfig>,
}

impl Default for PersistedConfig {
    fn default() -> Self {
        Self {
            preferences: OrionPreferences::default(),
            providers: default_providers(),
        }
    }
}

fn config_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("Gagal menentukan app_config_dir: {e}"))?;
    if !dir.exists() {
        fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder config: {e}"))?;
    }
    Ok(dir.join(CONFIG_FILE_NAME))
}

pub fn load_config(app: &AppHandle) -> PersistedConfig {
    let Ok(path) = config_path(app) else {
        return PersistedConfig::default();
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return PersistedConfig::default();
    };
    serde_json::from_str::<PersistedConfig>(&raw).unwrap_or_default()
}

pub fn save_config(app: &AppHandle, cfg: &PersistedConfig) -> Result<(), String> {
    let path = config_path(app)?;
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("Gagal serialize config: {e}"))?;
    let tmp_path = path.with_extension("json.tmp");
    let bak_path = path.with_extension("json.bak");
    fs::write(&tmp_path, json).map_err(|e| format!("Gagal menulis temp config: {e}"))?;
    if path.exists() {
        let _ = fs::copy(&path, &bak_path);
        let _ = fs::remove_file(&path);
    }
    if let Err(err) = fs::rename(&tmp_path, &path) {
        if bak_path.exists() && !path.exists() {
            let _ = fs::copy(&bak_path, &path);
        }
        return Err(format!("Gagal mengganti file config: {err}"));
    }
    let _ = fs::remove_file(&bak_path);
    Ok(())
}
