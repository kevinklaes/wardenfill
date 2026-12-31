//! Acceptance tests for the settings window's behaviour (change
//! add-native-picker): what saving does with the values typed, and how the
//! hotkey is switched. The window itself is drawn by the macOS app; these
//! drive the same form and hotkey logic it uses.

use wardenfill_core::apps::KnownApp;
use wardenfill_core::settings::Settings;
use wardenfill_core::settings_form::{
    hotkey_symbols, normalize_hotkey, switch_hotkey, Field, HotkeyRegistry, SettingsForm,
};

#[test]
fn app_022_saving_valid_values() {
    let base = Settings::default();
    let mut f = SettingsForm::from_settings(&base);
    f.hotkey = "Command + Option + p".into();
    f.vault_client_path = " /opt/homebrew/bin/bwx ".into();
    f.sync_interval_minutes = "30".into();
    f.http_allowlist = "router.lan, http://NAS.lan:5000/\nrouter.lan".into();
    f.auto_submit_sites = "https://Example.com/, intranet.example.org".into();
    f.disabled_apps = "com.google.Chrome".into();
    f.lock_on_sleep = false;
    f.copy_totp_after_fill = false;
    f.use_dialog_picker = true;
    let s = f.apply(&base).expect("valid");
    assert_eq!(s.hotkey, "cmd+alt+P");
    assert_eq!(s.vault_client_path, "/opt/homebrew/bin/bwx");
    assert_eq!(s.sync_interval_minutes, 30);
    assert_eq!(s.http_allowlist, ["router.lan", "nas.lan:5000"]);
    assert_eq!(s.auto_submit_sites, ["example.com", "intranet.example.org"]);
    assert_eq!(s.disabled_apps, ["com.google.Chrome"]);
    assert!(!s.lock_on_sleep && !s.copy_totp_after_fill);
    assert_eq!(s.picker, "dialog");

    // What is saved is what the app reads back, and the window shows it again.
    let json = serde_json::to_string_pretty(&s).unwrap();
    let back: Settings = serde_json::from_str(&json).unwrap();
    assert_eq!(back, s);
    let shown = SettingsForm::from_settings(&back);
    assert_eq!(shown.http_allowlist, "router.lan, nas.lan:5000");
    assert_eq!(shown.apply(&back).unwrap(), s);
}

#[test]
fn app_023_invalid_values_are_named_and_nothing_is_saved() {
    let base = Settings::default();
    let mut f = SettingsForm::from_settings(&base);
    f.hotkey = "shift+L".into();
    f.vault_client_path = "  ".into();
    f.sync_interval_minutes = "0".into();
    f.http_allowlist = "https://router.lan".into();
    f.auto_submit_sites = "not a site".into();
    f.disabled_apps = "Google Chrome".into();
    let errors = f.apply(&base).unwrap_err();
    let fields: Vec<Field> = errors.iter().map(|e| e.field).collect();
    assert_eq!(
        fields,
        [
            Field::Hotkey,
            Field::VaultClientPath,
            Field::SyncInterval,
            Field::HttpAllowlist,
            Field::AutoSubmitSites,
            Field::DisabledApps
        ]
    );
    assert!(errors[0].message.contains("cmd, ctrl or alt"));
    assert!(errors[5].message.contains("osascript -e 'id of app"));
    for e in &errors {
        assert!(!e.field.label().is_empty() && !e.field.hint().is_empty());
    }
}

#[test]
fn app_024_settings_not_in_the_window_are_kept() {
    let base = Settings {
        extra_apps: vec![KnownApp {
            name: "Some App".into(),
            bundle_ids: vec!["com.example.someapp".into()],
            domains: vec![],
        }],
        key_delay_ms: 9,
        vault_client: "rbw".into(),
        ..Settings::default()
    };
    let s = SettingsForm::from_settings(&base).apply(&base).unwrap();
    assert_eq!(s, base);
}

#[test]
fn app_025_hotkey_spellings() {
    for (typed, stored, shown) in [
        ("cmd+shift+L", "cmd+shift+L", "⌘⇧L"),
        ("shift+command+l", "cmd+shift+L", "⌘⇧L"),
        ("ctrl+alt+F5", "ctrl+alt+F5", "⌃⌥F5"),
        ("⌘ + ⇧ + 1", "cmd+shift+1", "⌘⇧1"),
    ] {
        let n = normalize_hotkey(typed).unwrap();
        assert_eq!(n, stored, "{typed}");
        assert_eq!(hotkey_symbols(&n), shown);
    }
    for bad in ["", "cmd+shift", "cmd+L+K", "cmd+Return", "cmd+F13", "L"] {
        assert!(normalize_hotkey(bad).is_err(), "{bad}");
    }
}

#[derive(Default)]
struct FakeRegistry {
    registered: Vec<String>,
    taken: Vec<String>,
}

impl HotkeyRegistry for FakeRegistry {
    fn register(&mut self, h: &str) -> Result<(), String> {
        if self.taken.iter().any(|t| t == h) {
            return Err("another app uses it".into());
        }
        self.registered.push(h.into());
        Ok(())
    }
    fn unregister(&mut self, h: &str) {
        self.registered.retain(|r| r != h);
    }
}

#[test]
fn app_020_change_hotkey() {
    let mut reg = FakeRegistry {
        registered: vec!["cmd+shift+L".into()],
        ..Default::default()
    };
    switch_hotkey(&mut reg, "cmd+shift+L", "cmd+alt+P").unwrap();
    assert_eq!(reg.registered, ["cmd+alt+P"], "new works, old does nothing");
}

#[test]
fn app_021_hotkey_conflict_keeps_the_old_one() {
    let mut reg = FakeRegistry {
        registered: vec!["cmd+shift+L".into()],
        taken: vec!["cmd+alt+P".into()],
    };
    let e = switch_hotkey(&mut reg, "cmd+shift+L", "cmd+alt+P").unwrap_err();
    assert!(
        e.contains("⌘⌥P couldn't be set") && e.contains("⌘⇧L still works"),
        "{e}"
    );
    assert_eq!(reg.registered, ["cmd+shift+L"]);
}
