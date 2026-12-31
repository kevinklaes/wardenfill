//! Where settings and recent-use data live. Neither holds vault data:
//! settings are preferences, recent use is item ids with a counter.

use std::collections::BTreeMap;
use std::path::PathBuf;

use wardenfill_core::matching::RecentUse;
use wardenfill_core::settings::Settings;
use wardenfill_vault::{CliVault, ClientKind};

pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("WARDENFILL_CONFIG_DIR") {
        return PathBuf::from(d);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/wardenfill")
    } else {
        home.join(".config/wardenfill")
    }
}

pub fn settings_path() -> PathBuf {
    dir().join("settings.json")
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn recent_path() -> PathBuf {
    dir().join("recent.json")
}

/// Loads settings, writing the defaults on first run so they're easy to edit.
pub fn load_settings() -> Settings {
    let path = settings_path();
    match std::fs::read(&path) {
        Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
            log::warn!("settings file unreadable ({e}); using defaults");
            Settings::default()
        }),
        Err(_) => {
            let s = Settings::default();
            if std::fs::create_dir_all(dir()).is_ok() {
                if let Ok(j) = serde_json::to_vec_pretty(&s) {
                    let _ = std::fs::write(&path, j);
                }
            }
            s
        }
    }
}

/// Writes the settings (from the settings window).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn save_settings(s: &Settings) -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let j = serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(settings_path(), j).map_err(|e| e.to_string())
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn pins_path() -> PathBuf {
    dir().join("pins.json")
}

/// Which signer the user allowed for each app (bundle id → signer).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn load_pins() -> BTreeMap<String, String> {
    std::fs::read(pins_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn save_pins(p: &BTreeMap<String, String>) {
    if std::fs::create_dir_all(dir()).is_ok() {
        if let Ok(j) = serde_json::to_vec_pretty(p) {
            let _ = std::fs::write(pins_path(), j);
        }
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn load_recent() -> RecentUse {
    std::fs::read(recent_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn save_recent(r: &RecentUse) {
    if std::fs::create_dir_all(dir()).is_ok() {
        if let Ok(j) = serde_json::to_vec(r) {
            let _ = std::fs::write(recent_path(), j);
        }
    }
}

pub fn vault(settings: &Settings) -> CliVault {
    CliVault::new(
        ClientKind::parse(&settings.vault_client),
        &settings.vault_client_path,
    )
}
