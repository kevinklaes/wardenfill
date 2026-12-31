//! User settings. They never contain vault data.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::page::PageUrl;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Global hotkey, e.g. "cmd+shift+L" (Q1 default).
    pub hotkey: String,
    /// Path to the vault client (`bwx`, or `rbw` with `vault_client = "rbw"`).
    pub vault_client_path: String,
    /// `"bwx"` (default) or `"rbw"`.
    pub vault_client: String,
    pub lock_on_sleep: bool,
    pub sync_interval_minutes: u32,
    /// Hosts (optionally with port) where plain http is allowed, e.g.
    /// "router.lan" or "nas.lan:5000".
    pub http_allowlist: Vec<String>,
    /// Base domains where the helper presses Return after a fill (Q3).
    pub auto_submit_sites: Vec<String>,
    /// Copy the TOTP code after filling a login that has one (Q6).
    pub copy_totp_after_fill: bool,
    /// Bundle ids of browsers or apps to leave alone.
    pub disabled_apps: Vec<String>,
    /// Apps to add to the built-in list (name, bundle ids, web domains).
    pub extra_apps: Vec<crate::apps::KnownApp>,
    /// Pause between typed characters, in milliseconds.
    pub key_delay_ms: u64,
    /// Wait after the picker closes for focus to return to the field.
    pub focus_settle_ms: u64,
    /// `"panel"` (default): the picker panel; `"dialog"`: the plain macOS
    /// dialog from the first version.
    pub picker: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: "cmd+shift+L".into(),
            vault_client_path: "bwx".into(),
            vault_client: "bwx".into(),
            lock_on_sleep: true,
            sync_interval_minutes: 15,
            http_allowlist: Vec::new(),
            auto_submit_sites: Vec::new(),
            copy_totp_after_fill: true,
            disabled_apps: Vec::new(),
            extra_apps: Vec::new(),
            key_delay_ms: 4,
            focus_settle_ms: 150,
            picker: "panel".into(),
        }
    }
}

impl Settings {
    pub fn http_allowed(&self, url: &PageUrl) -> bool {
        let host = url.host();
        let host_port = url.host_and_port();
        self.http_allowlist.iter().any(|a| {
            let a = a
                .trim()
                .trim_start_matches("http://")
                .trim_end_matches('/')
                .to_ascii_lowercase();
            a == host || a == host_port
        })
    }

    pub fn auto_submit(&self, url: &PageUrl) -> bool {
        let bd = url.base_domain();
        self.auto_submit_sites
            .iter()
            .any(|s| s.eq_ignore_ascii_case(&bd))
    }

    pub fn key_delay(&self) -> Duration {
        Duration::from_millis(self.key_delay_ms)
    }

    pub fn focus_settle(&self) -> Duration {
        Duration::from_millis(self.focus_settle_ms)
    }
}
