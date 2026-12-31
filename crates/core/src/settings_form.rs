//! The settings window's fields and checks, with no UI (spec: menu-bar-app,
//! change add-native-picker). The macOS window shows these fields as text
//! boxes and checkboxes; saving runs `SettingsForm::apply`, which either
//! returns the new settings or says what's wrong with which field, and the
//! settings file is only written when everything is valid.

use crate::settings::Settings;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Hotkey,
    VaultClientPath,
    SyncInterval,
    HttpAllowlist,
    AutoSubmitSites,
    DisabledApps,
}

impl Field {
    pub fn label(self) -> &'static str {
        match self {
            Self::Hotkey => "Fill hotkey",
            Self::VaultClientPath => "Vault client",
            Self::SyncInterval => "Sync every (minutes)",
            Self::HttpAllowlist => "Allow plain http on",
            Self::AutoSubmitSites => "Press Return after filling on",
            Self::DisabledApps => "Leave these apps alone",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Hotkey => "for example cmd+shift+L",
            Self::VaultClientPath => "bwx, or a full path",
            Self::SyncInterval => "1 to 1440",
            Self::HttpAllowlist => "hosts, comma separated, e.g. router.lan, nas.lan:5000",
            Self::AutoSubmitSites => "sites, comma separated, e.g. example.com",
            Self::DisabledApps => "bundle ids, comma separated, e.g. com.google.Chrome",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    pub field: Field,
    pub message: String,
}

/// Every value the window edits, as the user typed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsForm {
    pub hotkey: String,
    pub vault_client_path: String,
    pub sync_interval_minutes: String,
    pub http_allowlist: String,
    pub auto_submit_sites: String,
    pub disabled_apps: String,
    pub lock_on_sleep: bool,
    pub copy_totp_after_fill: bool,
    /// Use the plain macOS dialog instead of the picker panel.
    pub use_dialog_picker: bool,
}

impl SettingsForm {
    pub fn from_settings(s: &Settings) -> Self {
        Self {
            hotkey: s.hotkey.clone(),
            vault_client_path: s.vault_client_path.clone(),
            sync_interval_minutes: s.sync_interval_minutes.to_string(),
            http_allowlist: s.http_allowlist.join(", "),
            auto_submit_sites: s.auto_submit_sites.join(", "),
            disabled_apps: s.disabled_apps.join(", "),
            lock_on_sleep: s.lock_on_sleep,
            copy_totp_after_fill: s.copy_totp_after_fill,
            use_dialog_picker: s.picker == "dialog",
        }
    }

    /// The new settings (everything the form doesn't show is kept from
    /// `base`), or every problem found.
    pub fn apply(&self, base: &Settings) -> Result<Settings, Vec<FieldError>> {
        let mut errors = Vec::new();
        let mut err = |field, message: String| errors.push(FieldError { field, message });
        let mut s = base.clone();

        match normalize_hotkey(&self.hotkey) {
            Ok(h) => s.hotkey = h,
            Err(m) => err(Field::Hotkey, m),
        }
        let path = self.vault_client_path.trim();
        if path.is_empty() {
            err(
                Field::VaultClientPath,
                "Enter bwx, or the full path to it.".into(),
            );
        } else {
            s.vault_client_path = path.to_string();
        }
        match self.sync_interval_minutes.trim().parse::<u32>() {
            Ok(n) if (1..=1440).contains(&n) => s.sync_interval_minutes = n,
            _ => err(
                Field::SyncInterval,
                "Enter a whole number of minutes from 1 to 1440.".into(),
            ),
        }
        match list(&self.http_allowlist, check_host) {
            Ok(v) => s.http_allowlist = v,
            Err(m) => err(Field::HttpAllowlist, m),
        }
        match list(&self.auto_submit_sites, check_site) {
            Ok(v) => s.auto_submit_sites = v,
            Err(m) => err(Field::AutoSubmitSites, m),
        }
        match list(&self.disabled_apps, check_bundle_id) {
            Ok(v) => s.disabled_apps = v,
            Err(m) => err(Field::DisabledApps, m),
        }
        s.lock_on_sleep = self.lock_on_sleep;
        s.copy_totp_after_fill = self.copy_totp_after_fill;
        s.picker = if self.use_dialog_picker {
            "dialog"
        } else {
            "panel"
        }
        .into();

        if errors.is_empty() {
            Ok(s)
        } else {
            Err(errors)
        }
    }
}

fn list(text: &str, check: fn(&str) -> Result<String, String>) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for raw in text.split([',', '\n']) {
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }
        let v = check(t)?;
        if !out.contains(&v) {
            out.push(v);
        }
    }
    Ok(out)
}

fn check_host(t: &str) -> Result<String, String> {
    let h = t
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_ascii_lowercase();
    let (host, port) = match h.rsplit_once(':') {
        Some((a, p)) => (a.to_string(), Some(p.to_string())),
        None => (h.clone(), None),
    };
    let host_ok = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    let port_ok = port
        .as_deref()
        .is_none_or(|p| p.parse::<u16>().is_ok_and(|n| n > 0));
    if host_ok && port_ok && !h.contains("://") {
        Ok(h)
    } else {
        Err(format!(
            "\"{t}\" isn't a host name (with an optional :port)."
        ))
    }
}

fn check_site(t: &str) -> Result<String, String> {
    let s = t
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_ascii_lowercase();
    let ok = (s.contains('.') || s == "localhost")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    if ok {
        Ok(s)
    } else {
        Err(format!("\"{t}\" isn't a site like example.com."))
    }
}

fn check_bundle_id(t: &str) -> Result<String, String> {
    let ok = t.contains('.')
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    if ok {
        Ok(t.to_string())
    } else {
        Err(format!(
            "\"{t}\" isn't a bundle id like com.google.Chrome (find one with: osascript -e 'id of app \"Name\"')."
        ))
    }
}

/// Checks a hotkey such as `cmd+shift+L` and writes it the way the app
/// stores it: modifiers in a fixed order, the key in capitals. It needs
/// cmd, ctrl or alt, so plain typing can't trigger it.
pub fn normalize_hotkey(text: &str) -> Result<String, String> {
    let mut cmd = false;
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut key: Option<String> = None;
    for part in text.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "cmd" | "command" | "super" | "⌘" => cmd = true,
            "ctrl" | "control" | "⌃" => ctrl = true,
            "alt" | "option" | "opt" | "⌥" => alt = true,
            "shift" | "⇧" => shift = true,
            k => {
                if key.is_some() {
                    return Err("Use one key with modifiers, for example cmd+shift+L.".into());
                }
                let up = k.to_ascii_uppercase();
                let valid = (up.len() == 1 && up.chars().all(|c| c.is_ascii_alphanumeric()))
                    || up
                        .strip_prefix('F')
                        .and_then(|n| n.parse::<u8>().ok())
                        .is_some_and(|n| (1..=12).contains(&n));
                if !valid {
                    return Err(format!(
                        "\"{part}\" isn't a key wardenfill can use. Use a letter, a digit or F1 to F12."
                    ));
                }
                key = Some(up);
            }
        }
    }
    let Some(key) = key else {
        return Err("Add a key, for example cmd+shift+L.".into());
    };
    if !(cmd || ctrl || alt) {
        return Err("Include cmd, ctrl or alt, so normal typing can't trigger it.".into());
    }
    let mut out = Vec::new();
    if cmd {
        out.push("cmd");
    }
    if ctrl {
        out.push("ctrl");
    }
    if alt {
        out.push("alt");
    }
    if shift {
        out.push("shift");
    }
    let mut s = out.join("+");
    s.push('+');
    s.push_str(&key);
    Ok(s)
}

/// The hotkey with macOS symbols, e.g. `⌘⇧L`.
pub fn hotkey_symbols(normalized: &str) -> String {
    normalized
        .split('+')
        .map(|p| match p {
            "cmd" => "⌘".to_string(),
            "ctrl" => "⌃".to_string(),
            "alt" => "⌥".to_string(),
            "shift" => "⇧".to_string(),
            k => k.to_string(),
        })
        .collect()
}

/// Registers and unregisters global hotkeys (the app's real one wraps
/// macOS; tests use a fake).
pub trait HotkeyRegistry {
    fn register(&mut self, hotkey: &str) -> Result<(), String>;
    fn unregister(&mut self, hotkey: &str);
}

/// APP-020/021: switches from `old` to `new`. On failure the old hotkey
/// stays registered and the message says why.
pub fn switch_hotkey(reg: &mut dyn HotkeyRegistry, old: &str, new: &str) -> Result<(), String> {
    if old == new {
        return Ok(());
    }
    reg.register(new).map_err(|e| {
        format!(
            "{} couldn't be set as the fill hotkey ({e}). {} still works.",
            hotkey_symbols(new),
            hotkey_symbols(old)
        )
    })?;
    reg.unregister(old);
    Ok(())
}
