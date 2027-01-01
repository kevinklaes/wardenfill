//! Acceptance tests for the login picker (change add-native-picker): the
//! full fill flow with the picker driven by keys through the same model the
//! macOS panel draws. Test names start with the scenario ID.

use std::time::Duration;

use wardenfill_core::engine::FillOutcome;
use wardenfill_core::picker_model::{
    parse_key_script, Key, KeyScriptPicker, PickerModel, VISIBLE_ROWS,
};
use wardenfill_core::platform::{PickerItem, PickerRequest};
use wardenfill_e2e::fixtures::{fixture, BANK_TOTP_SECRET};
use wardenfill_e2e::memvault::MemVault;
use wardenfill_e2e::sim::{test_engine, SimBrowser, SimField, SimPage, SimPicker};

fn keys(script: &str) -> KeyScriptPicker {
    KeyScriptPicker {
        keys: parse_key_script(script).unwrap(),
        confirm_answer: false,
    }
}

fn keys_confirming(script: &str) -> KeyScriptPicker {
    KeyScriptPicker {
        keys: parse_key_script(script).unwrap(),
        confirm_answer: true,
    }
}

/// The request the engine builds for a page, as the panel would get it.
fn request_for(url: &str) -> PickerRequest {
    let sim = SimBrowser::new(SimPage::login(url, 0));
    let p = SimPicker::escape();
    test_engine().on_hotkey(&sim, &MemVault::default(), &p);
    p.last_request()
}

#[test]
fn pick_001_return_fills_preselected() {
    let sim = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0));
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &keys("ret"));
    assert!(
        matches!(out, FillOutcome::Filled { ref id, .. } if id == "google"),
        "{out:?}"
    );
    assert_eq!(sim.value("password"), fixture("google").password.unwrap());
}

#[test]
fn pick_002_arrow_keys_choose_another_account() {
    let r = request_for("https://shop.example.net/login");
    let m = PickerModel::new(r.clone());
    assert_eq!(m.rows().len(), 2);
    let second = m.rows()[1].id.clone();
    let sim = SimBrowser::new(SimPage::login("https://shop.example.net/login", 0));
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &keys("down ret"));
    assert!(
        matches!(out, FillOutcome::Filled { ref id, .. } if *id == second),
        "{out:?}"
    );
    // Up at the top and down at the bottom stay put.
    let mut m = PickerModel::new(r);
    m.key(Key::Up);
    assert_eq!(m.selected(), Some(0));
    m.key(Key::Down);
    m.key(Key::Down);
    assert_eq!(m.selected(), Some(1));
}

#[test]
fn pick_003_escape_types_nothing() {
    let sim = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0));
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &keys("down esc"));
    assert_eq!(out, FillOutcome::Cancelled);
    assert_eq!(sim.typed_total(), "");
}

#[test]
fn pick_010_search_finds_a_login_saved_elsewhere() {
    // On the shop, typing "router" finds the router login, which isn't
    // saved for the shop, so filling it needs a confirm.
    let sim = SimBrowser::new(SimPage::login("https://shop.example.net/login", 0));
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &keys("type:router ret"));
    assert_eq!(out, FillOutcome::Cancelled, "confirm declined");
    assert_eq!(sim.typed_total(), "");

    let out = test_engine().on_hotkey(
        &sim,
        &MemVault::default(),
        &keys_confirming("type:router ret"),
    );
    assert!(
        matches!(out, FillOutcome::Filled { ref id, .. } if id == "router"),
        "{out:?}"
    );
    assert_eq!(sim.value("password"), fixture("router").password.unwrap());
}

#[test]
fn pick_011_search_words_match_name_or_username() {
    let mut m = PickerModel::new(request_for("https://shop.example.net/login"));
    let shop_b_user = fixture("shop_b").username.unwrap();
    for c in shop_b_user.chars() {
        m.key(Key::Char(c));
    }
    assert_eq!(
        m.rows().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["shop_b"]
    );
    assert_eq!(m.selected(), Some(0));

    let mut m = PickerModel::new(request_for("https://shop.example.net/login"));
    for c in "zzz no such login".chars() {
        m.key(Key::Char(c));
    }
    assert!(m.rows().is_empty());
    assert_eq!(m.selected(), None);
    assert_eq!(m.key(Key::Return), None, "Return does nothing with no rows");
    assert!(m.hints().contains("No login matches"));
}

#[test]
fn pick_012_clearing_the_search_restores_the_list() {
    let r = request_for("https://accounts.google.com/");
    let mut m = PickerModel::new(r.clone());
    m.key(Key::Char('b'));
    m.key(Key::Char('a'));
    assert_ne!(m.rows(), r.items.as_slice());
    m.key(Key::Backspace);
    m.key(Key::Backspace);
    assert_eq!(m.rows(), r.items.as_slice());
    assert_eq!(m.selected(), r.preselect);
    assert_eq!(m.query(), "");
}

/// What the panel does after a paste, a cut or typing over a selection: the
/// model gets the whole new text at once.
#[test]
fn pick_013_replacing_the_whole_search() {
    let r = request_for("https://shop.example.net/login");
    let mut m = PickerModel::new(r.clone());
    m.set_query("google");
    assert!(m.rows().iter().any(|i| i.id == "google"));
    m.set_query("router");
    assert!(!m.rows().is_empty());
    assert!(m.rows().iter().all(|i| i.id == "router"), "{:?}", m.rows());
    assert_eq!(m.selected(), Some(0));
    m.set_query("");
    assert_eq!(m.rows(), r.items.as_slice());
    assert_eq!(m.selected(), r.preselect);
    assert_eq!(m.query(), "");
}

#[test]
fn pick_020_copy_username_and_password() {
    let sim = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0));
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &keys("cmd1"));
    assert_eq!(
        out,
        FillOutcome::Copied {
            id: "google".into()
        }
    );
    assert_eq!(
        sim.state.borrow().clipboard.as_ref().map(|c| c.0.as_str()),
        fixture("google").username
    );
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &keys("cmd2"));
    assert_eq!(
        out,
        FillOutcome::Copied {
            id: "google".into()
        }
    );
    let clip = sim.state.borrow().clipboard.clone().unwrap();
    assert_eq!(Some(clip.0.as_str()), fixture("google").password);
    assert_eq!(clip.1, Duration::from_secs(15));
    assert_eq!(sim.typed_total(), "", "copying types nothing");
}

#[test]
fn pick_021_fill_code_only_for_logins_with_one() {
    let v = MemVault::default();
    let sim = SimBrowser::new(SimPage::new(
        "https://bank.com/otp",
        vec![SimField::text("code")],
        0,
    ));
    v.unix_time.set({
        use wardenfill_core::platform::Platform;
        sim.unix_time()
    });
    let out = test_engine().on_hotkey(&sim, &v, &keys("cmd3"));
    assert_eq!(
        out,
        FillOutcome::CodeFilled { id: "bank".into() },
        "{out:?}"
    );
    let now = {
        use wardenfill_core::platform::Platform;
        sim.unix_time()
    };
    assert_eq!(
        sim.value("code"),
        wardenfill_e2e::totp::code(BANK_TOTP_SECRET, now)
    );

    // Google has no code: refused, nothing typed. (The vault list doesn't
    // say which logins have a code, so the picker can't hide ⌘3.)
    let sim = SimBrowser::new(SimPage::new(
        "https://accounts.google.com/otp",
        vec![SimField::text("code")],
        0,
    ));
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &keys("cmd3"));
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("has no one-time code")),
        "{out:?}"
    );
    assert_eq!(sim.typed_total(), "");
}

#[test]
fn pick_030_click_a_row() {
    let r = request_for("https://shop.example.net/login");
    let second = r.items[1].id.clone();
    let sim = SimBrowser::new(SimPage::login("https://shop.example.net/login", 0));
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &keys("click:1"));
    assert!(
        matches!(out, FillOutcome::Filled { ref id, .. } if *id == second),
        "{out:?}"
    );
}

#[test]
fn pick_031_long_lists_scroll_with_the_selection() {
    let items: Vec<PickerItem> = (0..20)
        .map(|i| PickerItem {
            id: format!("id{i}"),
            name: format!("Login {i:02}"),
            username: None,
            matched: true,
            has_totp: false,
        })
        .collect();
    let mut m = PickerModel::new(PickerRequest {
        host: "example.com".into(),
        items,
        preselect: Some(0),
        ..Default::default()
    });
    for _ in 0..12 {
        m.key(Key::Down);
    }
    let (top, rows) = m.visible();
    assert_eq!(rows.len(), VISIBLE_ROWS);
    assert!(top <= 12 && 12 < top + VISIBLE_ROWS, "top {top}");
    // A click is on the visible row, not the list position.
    assert_eq!(
        m.key(Key::Click(0)),
        Some(wardenfill_core::platform::PickerChoice::Item {
            id: format!("id{top}"),
            action: wardenfill_core::platform::PickerAction::Fill
        })
    );
}

#[test]
fn pick_040_picker_never_holds_a_secret() {
    let r = request_for("https://shop.example.net/login");
    assert!(!r.others.is_empty(), "search covers the rest of the vault");
    let dump = format!("{r:?}");
    for f in wardenfill_e2e::fixtures::LOGINS {
        if let Some(p) = f.password {
            assert!(!dump.contains(p), "{} password in the picker", f.key);
        }
    }
    assert!(!dump.contains(BANK_TOTP_SECRET));
}

#[test]
fn pick_041_unmatched_rows_say_so() {
    let r = request_for("https://shop.example.net/login");
    let other = &r.others[0];
    let (_, detail) = PickerModel::row_text(other);
    assert!(detail.contains("not saved for this site"), "{detail}");
    let (_, detail) = PickerModel::row_text(&r.items[0]);
    assert!(!detail.contains("not saved"), "{detail}");
}
