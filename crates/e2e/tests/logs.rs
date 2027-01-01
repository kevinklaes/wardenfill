//! VAULT-012: a full fill with debug logging leaves no username, password,
//! TOTP code or full URL in the helper's logs. Runs with the in-memory vault
//! everywhere and with the real client when a server is configured.

use std::sync::Mutex;

use wardenfill_core::engine::FillOutcome;
use wardenfill_core::vault::Vault;
use wardenfill_e2e::fixtures::{self, PASSWORD};
use wardenfill_e2e::memvault::MemVault;
use wardenfill_e2e::sim::{SimBrowser, SimField, SimPage, SimPicker};

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Capture;
impl log::Log for Capture {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        if wardenfill_e2e::seed::is_harness_http(r) {
            return;
        }
        LINES
            .lock()
            .unwrap()
            .push(format!("{} {} {}", r.level(), r.target(), r.args()));
    }
    fn flush(&self) {}
}

fn init() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Trace);
}

fn run_fills(v: &dyn Vault, ids: impl Fn(&str) -> String) {
    let mut e = wardenfill_e2e::sim::test_engine();
    let b = SimBrowser::new(SimPage::login("https://bank.com/login?session=abc123", 0));
    let out = e.on_hotkey(&b, v, &SimPicker::pick_id(&ids("bank")));
    assert!(matches!(out, FillOutcome::Filled { .. }), "{out:?}");
    b.navigate(SimPage::new(
        "https://bank.com/otp",
        vec![SimField::otp("code")],
        0,
    ));
    let out = e.on_hotkey(&b, v, &SimPicker::escape());
    assert!(matches!(out, FillOutcome::CodeFilled { .. }), "{out:?}");
    let code = b.value("code");
    assert_eq!(code.len(), 6);

    let logs = LINES.lock().unwrap().join("\n");
    assert!(!logs.is_empty(), "debug logging produced output");
    let mut forbidden: Vec<String> = fixtures::all_secrets()
        .iter()
        .map(|s| s.to_string())
        .collect();
    forbidden.extend(
        [
            "alice-bank",
            "bank.com",
            "https://bank.com/login",
            "session=abc123",
            &code,
        ]
        .map(String::from),
    );
    for f in forbidden {
        assert!(!logs.contains(&f), "log contains {f:?}:\n{logs}");
    }
}

#[test]
fn vault_012_nothing_secret_in_logs() {
    init();
    run_fills(&MemVault::default(), |k| k.to_string());

    if let Some(server) = wardenfill_e2e::server_or_skip("vault_012 (real client)") {
        for k in wardenfill_e2e::profile::available_kinds() {
            LINES.lock().unwrap().clear();
            let s = fixtures::seed_standard(&server, &fixtures::unique_email(), PASSWORD).unwrap();
            let p = wardenfill_e2e::profile::ClientProfile::login(
                k,
                &server,
                &s.account.email,
                PASSWORD,
            )
            .unwrap();
            run_fills(&p.vault(), |key| s.id(key).to_string());
        }
    }
}
