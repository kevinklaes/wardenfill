//! Tier A acceptance tests: the vault adapter and the fill engine against a
//! real Vaultwarden server through the real `bwx` (and `rbw`) client.
//!
//! Needs `WARDENFILL_VW_URL` (see `make tier-a`). Each test runs for every
//! client found (`WARDENFILL_CLIENTS=bwx,rbw` to require them).

use std::sync::OnceLock;
use std::time::Duration;

use wardenfill_core::card::{CardIndex, CardMeta};
use wardenfill_core::engine::{Engine, FillOutcome};
use wardenfill_core::page::PageUrl;
use wardenfill_core::picker_model::{parse_key_script, KeyScriptPicker};
use wardenfill_core::touchid::{self, Gate, SetupError, SetupStep, TouchIdState};
use wardenfill_core::vault::{Vault, VaultError, VaultStatus};
use wardenfill_e2e::fixtures::{self, fixture, seed_standard, Seeded, BANK_TOTP_SECRET, PASSWORD};
use wardenfill_e2e::profile::{available_kinds, client_program, ClientProfile};
use wardenfill_e2e::proxy::{host_port, Proxy};
use wardenfill_e2e::seed::{wait_alive, NewLogin};
use wardenfill_e2e::sim::{RecordingVault, SimBrowser, SimField, SimPage, SimPicker};
use wardenfill_e2e::touchid_standin::TouchIdStandIn;
use wardenfill_vault::{CliVault, ClientKind};

fn engine() -> Engine {
    wardenfill_e2e::sim::test_engine()
}

/// One seeded account shared by the read-only tests in this binary.
fn shared(server: &str) -> &'static Seeded {
    static S: OnceLock<Seeded> = OnceLock::new();
    S.get_or_init(|| {
        wait_alive(server, Duration::from_secs(60)).expect("server alive");
        seed_standard(server, &fixtures::unique_email(), PASSWORD).expect("seed")
    })
}

fn each_client(test: &str, f: impl Fn(&str, ClientKind)) {
    let Some(server) = wardenfill_e2e::server_or_skip(test) else {
        return;
    };
    let kinds = available_kinds();
    assert!(
        !kinds.is_empty(),
        "{test}: no vault client (bwx or rbw) found"
    );
    for k in kinds {
        eprintln!("{test}: {k:?}");
        f(&server, k);
    }
}

fn login(server: &str, kind: ClientKind, seeded: &Seeded) -> ClientProfile {
    ClientProfile::login(kind, server, &seeded.account.email, PASSWORD).expect("profile login")
}

// ---------- vault-access ----------

#[test]
fn vault_001_bwx_missing() {
    let v = CliVault::new(ClientKind::Bwx, "/nonexistent/bin/bwx");
    let e = v.status().unwrap_err();
    assert!(matches!(e, VaultError::ClientMissing { .. }), "{e:?}");
    assert!(e.to_string().contains("Vault client not found"));
    // The hotkey shows the same message instead of a picker.
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
    let p = SimPicker::preselected();
    let out = engine().on_hotkey(&b, &v, &p);
    assert!(
        matches!(out, FillOutcome::Failed(ref m) if m.contains("Vault client not found")),
        "{out:?}"
    );
    assert_eq!(p.shown(), 0);
    assert_eq!(b.typed_total(), "");
}

fn fake_client(dir: &std::path::Path, version_line: &str) -> std::path::PathBuf {
    let path = dir.join("bwx");
    std::fs::write(&path, format!("#!/bin/sh\necho '{version_line}'\n")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    path
}

#[test]
fn vault_002_untested_version() {
    let dir = tempfile::tempdir().unwrap();
    let v = CliVault::new(ClientKind::Bwx, fake_client(dir.path(), "bwx-cli 9.1.0"));
    let e = v.status().unwrap_err();
    let msg = e.to_string();
    assert!(
        msg.contains("bwx-cli 9.1.0") && msg.contains("bwx-cli 2.3.x"),
        "{msg}"
    );
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
    let out = engine().on_hotkey(&b, &v, &SimPicker::preselected());
    assert!(matches!(out, FillOutcome::Failed(_)), "{out:?}");
    assert_eq!(b.typed_total(), "");
}

#[test]
fn vault_002_tested_version_accepted() {
    each_client("vault_002_tested_version_accepted", |_, k| {
        let v = CliVault::new(k, client_program(k));
        v.check_version()
            .expect("installed client is a tested version");
    });
}

#[test]
fn vault_003_self_hosted_server() {
    each_client("vault_003_self_hosted_server", |server, k| {
        let s = shared(server);
        let p = login(server, k, s);
        let list = p.vault().list().expect("list");
        for l in fixtures::LOGINS {
            let item = list
                .iter()
                .find(|i| i.id == s.id(l.key))
                .unwrap_or_else(|| panic!("{} missing", l.key));
            assert_eq!(item.name, l.name);
            assert_eq!(item.username.as_deref(), l.username);
            assert_eq!(
                item.uris.iter().map(|u| u.uri.as_str()).collect::<Vec<_>>(),
                l.uris.iter().map(|u| u.0).collect::<Vec<_>>()
            );
        }
        assert!(
            list.iter().all(|i| i.id != s.id("note")),
            "secure notes are not logins"
        );
    });
}

#[cfg(target_os = "linux")]
fn found_in(memory: &[u8], needles: &[&str]) -> Vec<String> {
    needles
        .iter()
        .filter(|n| memory.windows(n.len()).any(|w| w == n.as_bytes()))
        .map(|n| n.to_string())
        .collect()
}

#[cfg(target_os = "linux")]
#[test]
fn vault_010_index_holds_no_passwords() {
    use std::process::Command;
    each_client("vault_010_index_holds_no_passwords", |server, k| {
        let s = shared(server);
        let p = login(server, k, s);
        let dir = tempfile::tempdir().unwrap();
        let dump = dir.path().join("memory");
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_wf-index-probe"));
        cmd.arg(if k == ClientKind::Rbw { "rbw" } else { "bwx" })
            .arg(client_program(k))
            .arg(&dump);
        for (key, val) in p.vault().envs() {
            cmd.env(key, val);
        }
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "probe failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let line = String::from_utf8(out.stdout).unwrap();
        assert!(line.starts_with("ready "), "probe said {line:?}");
        let count: usize = line.trim().trim_start_matches("ready ").parse().unwrap();
        assert_eq!(count, fixtures::LOGINS.len());

        let memory = std::fs::read(&dump).unwrap();
        // Sanity: the scan does find metadata that is in the index.
        assert_eq!(
            found_in(&memory, &["alice-bank"]),
            ["alice-bank"],
            "memory scan works"
        );
        let leaked = found_in(&memory, &fixtures::all_secrets());
        assert!(
            leaked.is_empty(),
            "index process memory holds secrets: {leaked:?}"
        );
    });
}

#[test]
fn vault_011_secret_fetched_per_fill() {
    each_client("vault_011_secret_fetched_per_fill", |server, k| {
        let s = shared(server);
        let p = login(server, k, s);
        let v = RecordingVault::new(p.vault());
        let b = SimBrowser::new(SimPage::login("https://shop.example.net/login", 0));
        let pick = s.id("shop_b").to_string();
        let out = engine().on_hotkey(&b, &v, &SimPicker::pick_id(&pick));
        assert!(matches!(out, FillOutcome::Filled { .. }), "{out:?}");
        assert_eq!(v.secret_requests(), [pick]);
        assert_eq!(b.value("username"), fixture("shop_b").username.unwrap());
        assert_eq!(b.value("password"), fixture("shop_b").password.unwrap());
    });
}

#[test]
fn vault_020_hotkey_while_locked() {
    each_client("vault_020_hotkey_while_locked", |server, k| {
        let s = shared(server);
        let p = login(server, k, s);
        p.vault().lock().unwrap();
        assert_eq!(p.vault().status().unwrap(), VaultStatus::Locked);

        let b = std::rc::Rc::new(SimBrowser::new(SimPage::login(
            "https://accounts.google.com/",
            0,
        )));
        let mut v = RecordingVault::new(p.vault());
        // While the unlock prompt is up, the user moves to another site.
        let b2 = b.clone();
        v.on_unlock = Some(Box::new(move || {
            b2.navigate(SimPage::login("https://bank.com/login", 0))
        }));
        let picker = SimPicker::escape();
        engine().on_hotkey(&*b, &v, &picker);
        assert!(v.calls().contains(&"unlock".to_string()));
        assert_eq!(p.vault().status().unwrap(), VaultStatus::Unlocked);
        assert_eq!(
            picker.last_request().host,
            "bank.com",
            "picker is for the page the user is on now"
        );
    });
}

#[test]
fn vault_021_unlock_cancelled() {
    each_client("vault_021_unlock_cancelled", |server, k| {
        let s = shared(server);
        let p = login(server, k, s);
        p.vault().lock().unwrap();
        p.set_pinentry(None); // the prompt is cancelled
        let b = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
        let picker = SimPicker::preselected();
        let out = engine().on_hotkey(&b, &p.vault(), &picker);
        assert_eq!(out, FillOutcome::Refused("Vault locked".into()));
        assert_eq!(b.state.borrow().notices, ["Vault locked"]);
        assert_eq!(picker.shown(), 0);
        assert_eq!(b.typed_total(), "");
    });
}

#[test]
fn vault_022_lock_drops_index() {
    // The macOS sleep and screen-lock hooks call `Engine::lock`; this covers
    // what that call does. The hooks themselves are a Tier B check.
    each_client("vault_022_lock_drops_index", |server, k| {
        let s = shared(server);
        let p = login(server, k, s);
        let v = p.vault();
        let mut e = engine();
        let b = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
        e.on_hotkey(&b, &v, &SimPicker::escape());
        assert!(e.index_len().is_some());
        e.lock(&v).unwrap();
        assert_eq!(e.index_len(), None);
        assert_eq!(v.status().unwrap(), VaultStatus::Locked);
    });
}

#[test]
fn vault_023_agent_lock_timeout() {
    each_client("vault_023_agent_lock_timeout", |server, k| {
        let s = shared(server);
        let p = login(server, k, s);
        let v = RecordingVault::new(p.vault());
        let mut e = engine();
        let b = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
        e.on_hotkey(&b, &v, &SimPicker::escape());
        assert!(e.index_len().is_some());

        p.config_set("lock_timeout", "1");
        // Config changes restart the agent locked on some clients; either
        // way, wait past the timeout.
        let _ = p.vault().unlock();
        std::thread::sleep(Duration::from_secs(4));
        assert_eq!(
            p.vault().status().unwrap(),
            VaultStatus::Locked,
            "agent locked itself"
        );
        p.config_set("lock_timeout", "3600");

        v.calls.borrow_mut().clear();
        let picker = SimPicker::escape();
        e.on_hotkey(&b, &v, &picker);
        let calls = v.calls();
        assert!(calls.contains(&"unlock".to_string()), "{calls:?}");
        assert!(
            calls.contains(&"list".to_string()),
            "stale index rebuilt: {calls:?}"
        );
        assert_eq!(picker.shown(), 1);
    });
}

#[test]
fn vault_030_new_item_appears_after_sync() {
    each_client("vault_030_new_item_appears_after_sync", |server, k| {
        let s = seed_standard(server, &fixtures::unique_email(), PASSWORD).expect("seed");
        let p = login(server, k, &s);
        let v = p.vault();
        let mut e = engine();
        let b = SimBrowser::new(SimPage::login("https://newsite.example/login", 0));
        let picker = SimPicker::escape();
        e.on_hotkey(&b, &v, &picker);
        assert!(picker.last_request().items.iter().all(|i| !i.matched));

        let id = s
            .account
            .add_login(&NewLogin {
                name: "New site",
                username: Some("new-user"),
                password: Some("wfsecret-new"),
                totp: None,
                notes: None,
                uris: &[("https://newsite.example", None)],
            })
            .unwrap();
        e.sync(&v).expect("sync now");
        b.navigate(SimPage::login("https://newsite.example/login", 0));
        let picker = SimPicker::preselected();
        let out = e.on_hotkey(&b, &v, &picker);
        assert!(
            matches!(out, FillOutcome::Filled { id: ref got, .. } if *got == id),
            "{out:?}"
        );
        assert_eq!(b.value("password"), "wfsecret-new");
    });
}

#[test]
fn vault_031_server_unreachable() {
    each_client("vault_031_server_unreachable", |server, k| {
        let s = shared(server);
        let proxy = Proxy::start(&host_port(server)).unwrap();
        let p = ClientProfile::login(k, &proxy.url(), &s.account.email, PASSWORD)
            .expect("login via proxy");
        let v = p.vault();
        let mut e = engine();
        e.sync(&v).expect("first sync");
        let synced_at = e.last_sync().expect("last sync time");

        proxy.set_up(false);
        assert!(e.sync(&v).is_err(), "sync fails while the server is down");
        assert_eq!(
            e.last_sync(),
            Some(synced_at),
            "menu keeps showing the last successful sync"
        );

        let b = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
        let out = e.on_hotkey(&b, &v, &SimPicker::preselected());
        assert!(
            matches!(out, FillOutcome::Filled { .. }),
            "fills keep working offline: {out:?}"
        );
        assert_eq!(b.value("password"), fixture("google").password.unwrap());
        proxy.set_up(true);
    });
}

// ---------- cards ----------

/// What the client itself prints, before the adapter reads it.
fn raw_json(p: &ClientProfile, args: &[&str]) -> serde_json::Value {
    let v = p.vault();
    let out = std::process::Command::new(v.resolved_program())
        .args(args)
        .envs(v.envs().iter().map(|(k, v)| (k, v)))
        .output()
        .expect("run the client");
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("client prints JSON")
}

#[test]
fn card_110_list_and_get_of_a_card_with_real_client() {
    // The adapter was written from the clients' source. This compares every
    // key and value, so a client that prints something else fails here.
    use serde_json::json;
    each_client(
        "card_110_list_and_get_of_a_card_with_real_client",
        |server, k| {
            let s = shared(server);
            let p = login(server, k, s);
            let list = raw_json(&p, &["list", "--raw"]);
            for c in fixtures::CARDS {
                let id = s.id(c.key);
                let entry = list
                    .as_array()
                    .expect("a list")
                    .iter()
                    .find(|e| e["id"] == id)
                    .unwrap_or_else(|| panic!("{} missing", c.key));
                assert_eq!(
                    *entry,
                    json!({
                        "id": id,
                        "name": c.name,
                        "user": null,
                        "folder": null,
                        "uris": null,
                        "type": "Card",
                    }),
                    "{k:?} list"
                );

                let fields: Vec<_> = c
                    .fields
                    .iter()
                    .map(|(name, value, ty)| {
                        let ty = match *ty {
                            fixtures::field_type::TEXT => "text",
                            fixtures::field_type::HIDDEN => "hidden",
                            other => panic!("no name for field type {other}"),
                        };
                        json!({ "name": name, "value": value, "type": ty })
                    })
                    .collect();
                assert_eq!(
                    raw_json(&p, &["get", "--raw", id]),
                    json!({
                        "id": id,
                        "folder": null,
                        "name": c.name,
                        "data": {
                            "cardholder_name": c.cardholder,
                            "number": c.number,
                            "brand": c.brand,
                            "exp_month": c.exp_month,
                            "exp_year": c.exp_year,
                            "code": c.code,
                        },
                        "fields": fields,
                        "notes": null,
                        "history": [],
                    }),
                    "{k:?} get"
                );
            }
        },
    );
}

#[test]
fn card_110_adapter_reads_cards_with_real_client() {
    each_client(
        "card_110_adapter_reads_cards_with_real_client",
        |server, k| {
            let s = shared(server);
            let p = login(server, k, s);
            let v = p.vault();
            let index = v.list_all().expect("list");
            assert_eq!(index.logins.len(), fixtures::LOGINS.len());
            let CardIndex::Listed(mut cards) = index.cards else {
                panic!("{k:?} lists no cards: {:?}", index.cards);
            };
            let mut expected: Vec<CardMeta> = fixtures::CARDS
                .iter()
                .map(|c| CardMeta {
                    id: s.id(c.key).into(),
                    name: c.name.into(),
                    brand: None,
                })
                .collect();
            cards.sort_by(|a, b| a.id.cmp(&b.id));
            expected.sort_by(|a, b| a.id.cmp(&b.id));
            assert_eq!(cards, expected);

            for c in fixtures::CARDS {
                let got = v.card(s.id(c.key)).expect("card");
                for (part, value, want) in [
                    ("number", &got.number, Some(c.number)),
                    ("name", &got.name, c.cardholder),
                    ("month", &got.exp_month, c.exp_month),
                    ("year", &got.exp_year, c.exp_year),
                    ("code", &got.code, c.code),
                    ("zip", &got.zip, c.zip),
                ] {
                    let value = value.as_ref().map(|v| v.as_str());
                    assert_eq!(value, want, "{}: {part}", c.key);
                }
                assert!(!got.zip_ambiguous);
            }
            // An entry that is gone, such as one deleted after the last list.
            let e = v.card("00000000-0000-4000-8000-000000000000").unwrap_err();
            assert_eq!(e, VaultError::NotFound);
        },
    );
}

// ---------- url-matching against the real client ----------

#[test]
fn match_types_come_from_get_not_list() {
    // Spike 0.4 finding, kept as a regression check: `list --raw` has no
    // match types; `get --raw` has them. If a client release adds them to
    // the list, this test fails and the adapter can use them directly.
    each_client("match_types_come_from_get_not_list", |server, k| {
        let s = shared(server);
        let p = login(server, k, s);
        let v = p.vault();
        let nas = v
            .list()
            .unwrap()
            .into_iter()
            .find(|l| l.id == s.id("nas"))
            .unwrap();
        assert!(!nas.match_types_known);
        let secret = v.secret(s.id("nas")).unwrap();
        let uris = secret.uris.expect("get has uris");
        assert_eq!(uris[0].match_type, Some(wardenfill_core::MatchType::Host));
    });
}

#[test]
fn match_003_and_006_real_rules_enforced_with_real_client() {
    each_client(
        "match_003_and_006_real_rules_enforced_with_real_client",
        |server, k| {
            let s = shared(server);
            let p = login(server, k, s);
            let v = p.vault();
            for (page, key) in [
                ("https://nas.local:5000/", "nas"),
                ("https://never.example.org/", "never"),
            ] {
                let b = SimBrowser::new(SimPage::login(page, 0));
                let picker = SimPicker::pick_id(s.id(key)).confirming(false);
                let out = engine().on_hotkey(&b, &v, &picker);
                assert_eq!(out, FillOutcome::Cancelled, "{page}");
                assert_eq!(b.typed_total(), "", "{page}");
            }
        },
    );
}

#[test]
fn match_020_two_accounts_with_real_client() {
    each_client("match_020_two_accounts_with_real_client", |server, k| {
        let s = shared(server);
        let p = login(server, k, s);
        let v = p.vault();
        let mut e = engine();
        let b = SimBrowser::new(SimPage::login("https://shop.example.net/login", 0));
        e.on_hotkey(&b, &v, &SimPicker::pick_id(s.id("shop_b")));
        b.navigate(SimPage::login("https://shop.example.net/login", 0));
        b.advance(Duration::from_secs(300));
        let picker = SimPicker::escape();
        e.on_hotkey(&b, &v, &picker);
        let ids: Vec<String> = picker
            .last_request()
            .items
            .iter()
            .map(|i| i.id.clone())
            .collect();
        assert_eq!(ids, [s.id("shop_b"), s.id("shop_a")]);
    });
}

// ---------- full fills with the real client ----------

#[test]
fn fill_010_username_and_password_with_real_client() {
    each_client(
        "fill_010_username_and_password_with_real_client",
        |server, k| {
            let s = shared(server);
            let p = login(server, k, s);
            let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0));
            let out = engine().on_hotkey(&b, &p.vault(), &SimPicker::preselected());
            assert!(
                matches!(
                    out,
                    FillOutcome::Filled {
                        username: true,
                        password: true,
                        ..
                    }
                ),
                "{out:?}"
            );
            let sub = b.submit();
            assert_eq!(sub.values[0].1, "alice@example.test");
            assert_eq!(sub.values[1].1, "wfsecret-google-yz@ü");
        },
    );
}

#[test]
fn totp_001_code_from_real_client() {
    each_client("totp_001_code_from_real_client", |server, k| {
        let s = shared(server);
        let p = login(server, k, s);
        let mut e = engine();
        let b = SimBrowser::new(SimPage::login("https://bank.com/login", 0));
        // Use real time so the client's code and ours agree.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        b.set_unix_offset(now % 30);
        let out = e.on_hotkey(&b, &p.vault(), &SimPicker::preselected());
        assert!(matches!(out, FillOutcome::Filled { .. }), "{out:?}");
        let (code, clear) = b
            .state
            .borrow()
            .clipboard
            .clone()
            .expect("code on clipboard");
        assert_eq!(clear, Duration::from_secs(30));
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let ok = [t.saturating_sub(30), t, t + 30]
            .iter()
            .any(|t| wardenfill_e2e::totp::code(BANK_TOTP_SECRET, *t) == code);
        assert!(ok, "code {code} is a valid current code");

        // TOTP-010: the OTP page takes the code without the picker.
        b.navigate(SimPage::new(
            "https://bank.com/otp",
            vec![SimField::otp("code")],
            0,
        ));
        let picker = SimPicker::escape();
        let out = e.on_hotkey(&b, &p.vault(), &picker);
        assert!(matches!(out, FillOutcome::CodeFilled { .. }), "{out:?}");
        assert_eq!(picker.shown(), 0);
        assert_eq!(b.value("code").len(), 6);
    });
}

#[test]
fn native_001_app_login_with_real_client() {
    // App URIs (macapp://, iosapp://) and their match rules survive the
    // real server and client.
    each_client("native_001_app_login_with_real_client", |server, k| {
        let s = shared(server);
        let p = login(server, k, s);
        let v = p.vault();
        for (bundle, name, key) in [
            ("com.tinyspeck.slackmacgap", "Slack", "slack_app"),
            ("us.zoom.xos", "zoom.us", "zoom_ios"),
        ] {
            let b = SimBrowser::new(SimPage::native_login(0)).with_app(bundle, name);
            let picker = SimPicker::preselected();
            let out = engine().on_hotkey(&b, &v, &picker);
            assert!(
                matches!(out, FillOutcome::Filled { ref id, .. } if *id == s.id(key)),
                "{bundle}: {out:?}"
            );
            assert!(picker.confirms.borrow().is_empty(), "{bundle}");
            assert_eq!(b.value("password"), fixture(key).password.unwrap());
        }
        // NEVER on an app URI is enforced from the real item.
        let b =
            SimBrowser::new(SimPage::native_login(0)).with_app("com.getdropbox.dropbox", "Dropbox");
        let picker = SimPicker::pick_id(s.id("never_app")).confirming(false);
        assert_eq!(engine().on_hotkey(&b, &v, &picker), FillOutcome::Cancelled);
        assert_eq!(b.typed_total(), "");
    });
}

#[test]
fn pick_010_search_with_real_client() {
    // Typing in the picker searches logins from the real vault, and a
    // login saved for another site fills only after the confirm.
    each_client("pick_010_search_with_real_client", |server, k| {
        let s = shared(server);
        let p = login(server, k, s);
        let v = p.vault();
        let script = parse_key_script("type:router ret").unwrap();
        let b = SimBrowser::new(SimPage::login("https://shop.example.net/login", 0));
        let out = engine().on_hotkey(
            &b,
            &v,
            &KeyScriptPicker {
                keys: script.clone(),
                confirm_answer: false,
            },
        );
        assert_eq!(out, FillOutcome::Cancelled);
        assert_eq!(b.typed_total(), "");
        let out = engine().on_hotkey(
            &b,
            &v,
            &KeyScriptPicker {
                keys: script,
                confirm_answer: true,
            },
        );
        assert!(
            matches!(out, FillOutcome::Filled { ref id, .. } if *id == s.id("router")),
            "{out:?}"
        );
        assert_eq!(b.value("password"), fixture("router").password.unwrap());
    });
}

// ---------- Touch ID unlock setup ----------
// The real server and the real bwx do the unlock; bwx's macOS-only
// `touchid` commands are answered by a stand-in (see touchid_standin.rs).

fn with_bwx(test: &str, f: impl Fn(&str)) {
    each_client(test, |server, k| {
        if k == ClientKind::Bwx {
            f(server)
        }
    });
}

#[test]
fn vault_040_touch_id_setup_from_a_locked_vault() {
    with_bwx("vault_040_touch_id_setup_from_a_locked_vault", |server| {
        let s = shared(server);
        let p = login(server, ClientKind::Bwx, s);
        p.vault().lock().unwrap();
        let t = TouchIdStandIn::new(&p, false, "off");
        let done = touchid::setup(&t.vault).expect("setup");
        assert_eq!(
            done,
            [
                SetupStep::UnlockedWithPassword,
                SetupStep::Enrolled,
                SetupStep::GateSet(Gate::Signing)
            ]
        );
        assert_eq!(
            t.calls(),
            [
                "touchid status",
                "unlock",
                "touchid enroll",
                "config set touchid_gate signing",
                "touchid status"
            ]
        );
        assert_eq!(t.state(), (true, "signing".into()));
        assert!(t.vault.touch_id().unwrap().ready());
        assert_eq!(p.vault().status().unwrap(), VaultStatus::Unlocked);
    });
}

#[test]
fn vault_040_touch_id_setup_when_the_agent_is_not_running() {
    // After a restart bwx's agent isn't running, and `bwx touchid status`
    // doesn't start it (found in a real Mac run).
    with_bwx(
        "vault_040_touch_id_setup_when_the_agent_is_not_running",
        |server| {
            let s = shared(server);
            let p = login(server, ClientKind::Bwx, s);
            p.vault().stop_agent();
            let t = TouchIdStandIn::new(&p, false, "off");
            let done = touchid::setup(&t.vault).expect("setup");
            assert_eq!(
                done,
                [
                    SetupStep::UnlockedWithPassword,
                    SetupStep::Enrolled,
                    SetupStep::GateSet(Gate::Signing)
                ]
            );
            assert_eq!(t.calls()[..3], ["touchid status", "lock", "touchid status"]);
            assert_eq!(t.state(), (true, "signing".into()));
        },
    );
}

#[test]
fn vault_041_touch_id_already_on() {
    with_bwx("vault_041_touch_id_already_on", |server| {
        let s = shared(server);
        let p = login(server, ClientKind::Bwx, s);
        p.vault().lock().unwrap();
        let t = TouchIdStandIn::new(&p, true, "signing");
        assert_eq!(touchid::setup(&t.vault).unwrap(), [SetupStep::AlreadyOn]);
        assert_eq!(t.calls(), ["touchid status"]);
        assert_eq!(
            p.vault().status().unwrap(),
            VaultStatus::Locked,
            "no unlock"
        );
    });
}

#[test]
fn vault_042_touch_id_gate_all_is_kept() {
    with_bwx("vault_042_touch_id_gate_all_is_kept", |server| {
        let s = shared(server);
        let p = login(server, ClientKind::Bwx, s);
        let t = TouchIdStandIn::new(&p, false, "all");
        assert_eq!(touchid::setup(&t.vault).unwrap(), [SetupStep::Enrolled]);
        assert_eq!(t.state(), (true, "all".into()));
        assert!(!t.calls().iter().any(|c| c.starts_with("config set")));
    });
}

#[test]
fn vault_043_touch_id_setup_unlock_cancelled() {
    with_bwx("vault_043_touch_id_setup_unlock_cancelled", |server| {
        let s = shared(server);
        let p = login(server, ClientKind::Bwx, s);
        p.vault().lock().unwrap();
        p.set_pinentry(None);
        let t = TouchIdStandIn::new(&p, false, "off");
        let e = touchid::setup(&t.vault).unwrap_err();
        assert_eq!(e, SetupError::UnlockCancelled);
        assert!(e.to_string().contains("Nothing was changed"));
        assert_eq!(t.calls(), ["touchid status", "unlock"]);
        assert_eq!(t.state(), (false, "off".into()));
        assert_eq!(p.vault().status().unwrap(), VaultStatus::Locked);
    });
}

#[test]
fn vault_044_client_without_touch_id() {
    // The real clients on this OS: rbw never has Touch ID, and bwx builds
    // other than macOS have no `touchid` command.
    each_client("vault_044_client_without_touch_id", |server, k| {
        let s = shared(server);
        let p = login(server, k, s);
        let state = p.vault().touch_id().unwrap();
        let TouchIdState::Unsupported(why) = &state else {
            panic!("{k:?}: {state:?}");
        };
        assert!(
            why.contains(if k == ClientKind::Rbw {
                "rbw has no Touch ID"
            } else {
                "macOS only"
            }),
            "{why}"
        );
        let e = touchid::setup(&p.vault()).unwrap_err();
        assert!(matches!(e, SetupError::Unsupported(_)), "{e:?}");
        assert!(state.describe().starts_with("not available"));
    });
}

#[test]
fn vault_045_touch_id_enrolled_but_turned_off() {
    with_bwx("vault_045_touch_id_enrolled_but_turned_off", |server| {
        let s = shared(server);
        let p = login(server, ClientKind::Bwx, s);
        p.vault().lock().unwrap();
        let t = TouchIdStandIn::new(&p, true, "off");
        assert!(t
            .vault
            .touch_id()
            .unwrap()
            .describe()
            .contains("turned off in bwx"));
        assert_eq!(
            touchid::setup(&t.vault).unwrap(),
            [SetupStep::GateSet(Gate::Signing)]
        );
        assert!(!t.calls().contains(&"unlock".to_string()));
        assert!(!t.calls().contains(&"touchid enroll".to_string()));
        assert_eq!(p.vault().status().unwrap(), VaultStatus::Locked);
    });
}

#[test]
fn page_url_parsing_of_seeded_uris() {
    // Every seeded URI parses as a saved URI (guards fixture typos).
    for l in fixtures::LOGINS {
        for (u, m) in l.uris {
            if *m != Some(4) {
                PageUrl::parse_saved(u).unwrap_or_else(|_| panic!("{u}"));
            }
        }
    }
}
