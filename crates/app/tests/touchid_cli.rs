//! Acceptance tests for `wardenfill touchid` and the Touch ID line in
//! `wardenfill doctor`: the real binary, the real bwx and a real
//! Vaultwarden, with bwx's macOS-only `touchid` commands answered by the
//! stand-in (see wardenfill_e2e::touchid_standin).

use std::process::{Command, Output};

use wardenfill_core::vault::{Vault, VaultStatus};
use wardenfill_e2e::fixtures::{unique_email, PASSWORD};
use wardenfill_e2e::profile::{available_kinds, ClientProfile};
use wardenfill_e2e::seed::{wait_alive, Account};
use wardenfill_e2e::touchid_standin::TouchIdStandIn;
use wardenfill_vault::ClientKind;

struct Setup {
    profile: ClientProfile,
    standin: TouchIdStandIn,
    config: tempfile::TempDir,
}

fn setup(test: &str) -> Option<Setup> {
    let server = wardenfill_e2e::server_or_skip(test)?;
    if !available_kinds().contains(&ClientKind::Bwx) {
        eprintln!("{test}: skipped (no bwx)");
        return None;
    }
    wait_alive(&server, std::time::Duration::from_secs(60)).expect("server alive");
    let email = unique_email();
    Account::register(&server, &email, PASSWORD).expect("register");
    let profile = ClientProfile::login(ClientKind::Bwx, &server, &email, PASSWORD).expect("login");
    profile.vault().lock().unwrap();
    let standin = TouchIdStandIn::new(&profile, false, "off");
    let config = tempfile::tempdir().unwrap();
    std::fs::write(
        config.path().join("settings.json"),
        serde_json::json!({
            "vault_client": "bwx",
            "vault_client_path": standin.vault.program(),
        })
        .to_string(),
    )
    .unwrap();
    Some(Setup {
        profile,
        standin,
        config,
    })
}

fn run(s: &Setup, cmd: &str) -> (Output, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_wardenfill"));
    c.arg(cmd).env("WARDENFILL_CONFIG_DIR", s.config.path());
    for (k, v) in s.profile.vault().envs() {
        c.env(k, v);
    }
    let o = c.output().unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    (o, text)
}

#[test]
fn app_041_touchid_command_turns_it_on() {
    let Some(s) = setup("app_041_touchid_command_turns_it_on") else {
        return;
    };
    let (_, text) = run(&s, "doctor");
    assert!(
        text.contains("Touch ID unlock: off. Run `wardenfill touchid`"),
        "{text}"
    );

    let (o, text) = run(&s, "touchid");
    assert!(o.status.success(), "{text}");
    assert!(text.contains("master password (needed once"), "{text}");
    assert!(text.contains("Set up Touch ID in bwx"), "{text}");
    assert!(text.contains("touchid_gate = signing"), "{text}");
    assert_eq!(s.standin.state(), (true, "signing".into()));
    assert_eq!(s.profile.vault().status().unwrap(), VaultStatus::Unlocked);

    let (_, text) = run(&s, "doctor");
    assert!(text.contains("Touch ID unlock: on"), "{text}");

    let (o, text) = run(&s, "touchid");
    assert!(o.status.success(), "{text}");
    assert!(text.contains("already on"), "{text}");
}

#[test]
fn app_041_touchid_command_unlock_cancelled() {
    let Some(s) = setup("app_041_touchid_command_unlock_cancelled") else {
        return;
    };
    s.profile.set_pinentry(None);
    let (o, text) = run(&s, "touchid");
    assert_eq!(o.status.code(), Some(1), "{text}");
    assert!(text.contains("Nothing was changed"), "{text}");
    assert_eq!(s.standin.state(), (false, "off".into()));
}
