//! Engine acceptance tests: the whole hotkey → context → match → pick →
//! fill flow against a simulated Orion and the fixture vault.
//!
//! These run on every OS without a server (in-memory vault that behaves like
//! `bwx`). `tier_a.rs` repeats the key flows against the real client and a
//! real Vaultwarden server; Tier B (real Orion) runs on a Mac.
//!
//! Test names start with the spec scenario they cover.

use std::time::Duration;

use wardenfill_core::engine::{Engine, FillOutcome};
use wardenfill_core::platform::{PickerAction, PickerChoice, Platform};
use wardenfill_e2e::fixtures::{fixture, BANK_TOTP_SECRET};
use wardenfill_e2e::memvault::MemVault;
use wardenfill_e2e::sim::{other_app, ScriptMode, SimBrowser, SimField, SimPage, SimPicker};

fn engine() -> Engine {
    wardenfill_e2e::sim::test_engine()
}

fn pw(key: &str) -> &'static str {
    fixture(key).password.unwrap()
}

fn user(key: &str) -> &'static str {
    fixture(key).username.unwrap()
}

// ---------- browser-context ----------

#[test]
fn ctx_001_unsupported_app() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
    b.with(|s| s.app = Some(other_app("Notes")));
    let p = SimPicker::preselected();
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("Notes isn't supported")),
        "{out:?}"
    );
    assert_eq!(b.typed_total(), "");
    assert_eq!(p.shown(), 0);
}

#[test]
fn ctx_001_unsupported_app_does_not_start_unlock() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
    b.with(|s| s.app = Some(other_app("Notes")));
    let v = MemVault::locked();
    engine().on_hotkey(&b, &v, &SimPicker::preselected());
    assert!(!v.unlocked.get());
}

#[test]
fn ctx_010_both_sources_agree() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0));
    let p = SimPicker::escape();
    engine().on_hotkey(&b, &MemVault::default(), &p);
    let r = p.last_request();
    assert_eq!(r.host, "accounts.google.com");
    assert!(r.notes.is_empty(), "{:?}", r.notes);
}

#[test]
fn ctx_011_sources_disagree() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
    b.with(|s| s.script = ScriptMode::Url("https://evil.example/".into()));
    let p = SimPicker::preselected();
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("couldn't be confirmed")),
        "{out:?}"
    );
    assert_eq!(b.typed_total(), "");
    assert_eq!(p.shown(), 0);
}

#[test]
fn ctx_012_url_cannot_be_read() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
    b.with(|s| {
        s.ax_url_available = false;
        s.script = ScriptMode::Denied;
    });
    let out = engine().on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("Automation for Orion")),
        "{out:?}"
    );
    assert_eq!(b.typed_total(), "");

    b.with(|s| s.script = ScriptMode::Unavailable);
    let out = engine().on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("Couldn't read the page address")),
        "{out:?}"
    );
    assert_eq!(b.typed_total(), "");
}

#[test]
fn ctx_013_single_source_needs_confirm() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
    b.with(|s| s.ax_url_available = false);
    let p = SimPicker::preselected().confirming(false);
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert_eq!(out, FillOutcome::Cancelled);
    assert!(p
        .last_request()
        .notes
        .iter()
        .any(|n| n == "Site not confirmed"));
    assert!(p.confirms.borrow()[0].contains("couldn't be confirmed"));
    assert_eq!(b.typed_total(), "");

    let p = SimPicker::preselected().confirming(true);
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert!(matches!(out, FillOutcome::Filled { .. }), "{out:?}");
}

#[test]
fn ctx_014_focus_not_in_web_content() {
    let mut page = SimPage::login("https://accounts.google.com/", 0);
    page.focus_in_chrome = true;
    let b = SimBrowser::new(page);
    let out = engine().on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("Click into the login field")),
        "{out:?}"
    );
    assert_eq!(b.typed_total(), "");
}

#[test]
fn ctx_015_browser_that_just_started() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
    b.with(|s| s.wakes_after = Some(Duration::from_millis(700)));
    let out = engine().on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
    assert!(matches!(out, FillOutcome::Filled { .. }), "{out:?}");
    assert_eq!(b.value("username"), user("google"));
    assert_eq!(b.value("password"), pw("google"));
    b.with(|s| assert!(s.notices.is_empty(), "{:?}", s.notices));
}

#[test]
fn ctx_016_field_never_shows() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
    b.with(|s| s.wakes_after = Some(Duration::from_secs(60)));
    let p = SimPicker::preselected();
    let start = b.now();
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("Click into the login field")),
        "{out:?}"
    );
    assert!(b.now() - start <= Duration::from_secs(2));
    assert_eq!(b.typed_total(), "");
    assert_eq!(p.shown(), 0);
}

#[test]
fn ctx_017_macos_keeps_the_page_from_us() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
    b.with(|s| {
        s.reads_refused = true;
        s.macos = (27, 3);
    });
    let p = SimPicker::preselected();
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("in Orion")
            && m.contains("System & App Protection Override")
            && !m.contains("Click into")),
        "{out:?}"
    );
    assert_eq!(b.typed_total(), "");
    assert_eq!(p.shown(), 0);
}

#[test]
fn ctx_020_cross_origin_iframe() {
    let b = SimBrowser::new(
        SimPage::login("https://shop.example.net/", 1).in_frame("https://auth.vendor.com/login"),
    );
    let p = SimPicker::preselected();
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("auth.vendor.com") && m.contains("shop.example.net")),
        "{out:?}"
    );
    assert_eq!(b.typed_total(), "");
    assert_eq!(p.shown(), 0);
}

#[test]
fn ctx_021_same_origin_iframe() {
    let b = SimBrowser::new(
        SimPage::login("https://accounts.google.com/", 0)
            .in_frame("https://accounts.google.com/frame"),
    );
    let out = engine().on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
    assert!(matches!(out, FillOutcome::Filled { .. }), "{out:?}");
    assert_eq!(b.value("password"), pw("google"));
}

#[test]
fn ctx_030_allowlisted_lan_host() {
    let b = SimBrowser::new(SimPage::login("http://router.lan/", 0));
    let mut e = engine();
    e.settings.http_allowlist = vec!["router.lan".into()];
    let p = SimPicker::preselected();
    let out = e.on_hotkey(&b, &MemVault::default(), &p);
    assert!(matches!(out, FillOutcome::Filled { .. }), "{out:?}");
    assert!(p.last_request().notes.iter().any(|n| n == "Not encrypted"));
    assert_eq!(b.value("username"), user("router"));
    assert_eq!(b.value("password"), pw("router"));
}

#[test]
fn ctx_030_http_host_not_allowlisted_is_refused() {
    let b = SimBrowser::new(SimPage::login("http://router.lan/", 0));
    let out = engine().on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("isn't a secure")),
        "{out:?}"
    );
    assert_eq!(b.typed_total(), "");
}

// ---------- url-matching through the engine ----------

#[test]
fn match_014_http_downgrade() {
    let b = SimBrowser::new(SimPage::login("http://bank.com/login", 0));
    let p = SimPicker::preselected();
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("bank.com isn't a secure (https) page")),
        "{out:?}"
    );
    assert_eq!(p.shown(), 0);
    assert_eq!(b.typed_total(), "");
}

#[test]
fn match_020_two_accounts_last_used_first() {
    let v = MemVault::default();
    let mut e = engine();
    let b = SimBrowser::new(SimPage::login("https://shop.example.net/login", 0));
    // Use the work account once.
    e.on_hotkey(&b, &v, &SimPicker::pick_id("shop_b"));
    b.navigate(SimPage::login("https://shop.example.net/login", 0));
    b.advance(Duration::from_secs(600));
    let p = SimPicker::preselected();
    e.on_hotkey(&b, &v, &p);
    let r = p.last_request();
    let ids: Vec<&str> = r.items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["shop_b", "shop_a"]);
    assert_eq!(r.preselect, Some(0));
    assert_eq!(b.value("username"), user("shop_b"));
}

#[test]
fn match_030_fill_non_matching_login_needs_confirm() {
    let b = SimBrowser::new(SimPage::login("https://unknown.example/", 0));
    let p = SimPicker::pick_id("google").confirming(false);
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert_eq!(out, FillOutcome::Cancelled);
    let r = p.last_request();
    assert!(r.items.iter().all(|i| !i.matched));
    assert_eq!(r.preselect, None);
    assert_eq!(
        p.confirms.borrow().as_slice(),
        ["This login isn't saved for unknown.example. Fill anyway?"]
    );
    assert_eq!(b.typed_total(), "");

    let p = SimPicker::pick_id("google").confirming(true);
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert!(matches!(out, FillOutcome::Filled { .. }), "{out:?}");
    assert_eq!(b.value("password"), pw("google"));
}

#[test]
fn match_003_host_port_rule_checked_before_typing() {
    // The client's listing has no match types, so the picker offers NAS on
    // any nas.local port; the real host rule is checked before typing.
    let b = SimBrowser::new(SimPage::login("https://nas.local:5000/", 0));
    let p = SimPicker::preselected().confirming(false);
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert_eq!(out, FillOutcome::Cancelled);
    assert!(p.confirms.borrow()[0].contains("isn't saved for nas.local"));
    assert_eq!(b.typed_total(), "");

    // The right port fills without a confirm.
    let b = SimBrowser::new(SimPage::login("https://nas.local:5001/", 0));
    let p = SimPicker::preselected();
    assert!(matches!(
        engine().on_hotkey(&b, &MemVault::default(), &p),
        FillOutcome::Filled { .. }
    ));
    assert!(p.confirms.borrow().is_empty());
}

#[test]
fn match_006_never_rule_checked_before_typing() {
    let b = SimBrowser::new(SimPage::login("https://never.example.org/", 0));
    let p = SimPicker::pick_id("never").confirming(false);
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert_eq!(out, FillOutcome::Cancelled);
    assert_eq!(b.typed_total(), "");
}

// ---------- credential-fill ----------

#[test]
fn fill_001_single_match() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0));
    let p = SimPicker::preselected();
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert!(
        matches!(out, FillOutcome::Filled { ref id, .. } if id == "google"),
        "{out:?}"
    );
    let r = p.last_request();
    assert_eq!(r.items.len(), 1);
    assert_eq!(r.preselect, Some(0));
}

#[test]
fn fill_003_dismiss() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0));
    let out = engine().on_hotkey(&b, &MemVault::default(), &SimPicker::escape());
    assert_eq!(out, FillOutcome::Cancelled);
    assert_eq!(b.typed_total(), "");
    assert_eq!(b.state.borrow().page.focus, Some(0));
    assert!(b.state.borrow().notices.is_empty());
}

#[test]
fn fill_010_focus_in_username_field() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0));
    engine().on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
    let sub = b.submit();
    assert_eq!(
        sub.values,
        vec![
            ("username".to_string(), user("google").to_string()),
            ("password".to_string(), pw("google").to_string())
        ]
    );
}

#[test]
fn fill_011_focus_in_password_field() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 1));
    let out = engine().on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
    assert!(
        matches!(
            out,
            FillOutcome::Filled {
                username: false,
                password: true,
                ..
            }
        ),
        "{out:?}"
    );
    assert_eq!(b.value("username"), "");
    assert_eq!(b.value("password"), pw("google"));
    assert_eq!(b.state.borrow().tabs, 0);
}

#[test]
fn fill_012_two_step_login() {
    let v = MemVault::default();
    let mut e = engine();
    let b = SimBrowser::new(SimPage::new(
        "https://twostep.example/login",
        vec![SimField::text("username"), SimField::button("next")],
        0,
    ));
    let p = SimPicker::preselected();
    let out = e.on_hotkey(&b, &v, &p);
    assert_eq!(
        out,
        FillOutcome::UsernameOnly {
            id: "twostep".into()
        }
    );
    assert_eq!(b.value("username"), user("twostep"));
    assert_eq!(
        b.typed_total(),
        user("twostep"),
        "no password typed on the first page"
    );

    // Next page: password only. No picker this time.
    b.navigate(SimPage::new(
        "https://twostep.example/password",
        vec![SimField::password("password")],
        0,
    ));
    b.advance(Duration::from_secs(20));
    let out = e.on_hotkey(&b, &v, &p);
    assert!(
        matches!(out, FillOutcome::Filled { password: true, .. }),
        "{out:?}"
    );
    assert_eq!(b.value("password"), pw("twostep"));
    assert_eq!(p.shown(), 1);
}

#[test]
fn fill_012_two_step_memory_expires_after_two_minutes() {
    let v = MemVault::default();
    let mut e = engine();
    let b = SimBrowser::new(SimPage::new(
        "https://twostep.example/login",
        vec![SimField::text("username"), SimField::button("next")],
        0,
    ));
    let p = SimPicker::escape();
    e.on_hotkey(&b, &v, &SimPicker::preselected());
    b.navigate(SimPage::new(
        "https://twostep.example/password",
        vec![SimField::password("password")],
        0,
    ));
    b.advance(Duration::from_secs(121));
    e.on_hotkey(&b, &v, &p);
    assert_eq!(p.shown(), 1, "picker opens again after the window");
    assert_eq!(b.value("password"), "");
}

#[test]
fn fill_014_no_auto_submit_by_default() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0));
    let out = engine().on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
    assert!(matches!(
        out,
        FillOutcome::Filled {
            submitted: false,
            ..
        }
    ));
    assert_eq!(b.state.borrow().returns, 0);
    assert!(b.state.borrow().submissions.is_empty());
}

#[test]
fn fill_014_auto_submit_when_turned_on_for_site() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0));
    let mut e = engine();
    e.settings.auto_submit_sites = vec!["google.com".into()];
    let out = e.on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
    assert!(matches!(
        out,
        FillOutcome::Filled {
            submitted: true,
            ..
        }
    ));
    assert_eq!(b.state.borrow().submissions.len(), 1);
}

#[test]
fn fill_020_focus_stolen_mid_fill() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 1));
    b.with(|s| s.steal_focus_after = Some(3));
    let out = engine().on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
    assert_eq!(
        out,
        FillOutcome::Stopped("Fill stopped: focus changed.".into())
    );
    let password = pw("google");
    // At most one chunk went out, and nothing after focus moved.
    assert_eq!(b.typed_total().chars().count(), 8);
    assert!(password.starts_with(&b.value("password")));
    assert_eq!(b.value("search"), "");
    assert!(b
        .state
        .borrow()
        .notices
        .iter()
        .any(|n| n.contains("focus changed")));
}

#[test]
fn fill_021_user_switches_app_mid_fill() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0));
    b.with(|s| s.switch_app_after = Some(2));
    let out = engine().on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
    assert!(matches!(out, FillOutcome::Stopped(_)), "{out:?}");
    assert_eq!(b.typed_into("com.example.messages"), "");
}

#[test]
fn fill_022_field_is_not_a_text_field() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 2));
    let out = engine().on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("isn't a text or password field")),
        "{out:?}"
    );
    assert_eq!(b.typed_total(), "");
}

#[test]
fn unicode_values_reach_the_field_unchanged() {
    // Engine side of FILL-030; the keyboard-layout part runs in Tier B.
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 1));
    engine().on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
    assert_eq!(b.value("password"), "wfsecret-google-yz@ü");
}

#[test]
fn fill_040_copy_password() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0));
    let p = SimPicker::new(|r| PickerChoice::Item {
        id: r.items[0].id.clone(),
        action: PickerAction::CopyPassword,
    });
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert_eq!(
        out,
        FillOutcome::Copied {
            id: "google".into()
        }
    );
    assert_eq!(b.typed_total(), "");
    assert_eq!(
        b.state.borrow().clipboard,
        Some((pw("google").to_string(), Duration::from_secs(15)))
    );
}

// ---------- totp ----------

fn bank_fill(e: &mut Engine, v: &MemVault, b: &SimBrowser) {
    v.unix_time.set(b_unix(b));
    let out = e.on_hotkey(b, v, &SimPicker::preselected());
    assert!(matches!(out, FillOutcome::Filled { .. }), "{out:?}");
}

fn b_unix(b: &SimBrowser) -> u64 {
    use wardenfill_core::platform::Platform;
    b.unix_time()
}

#[test]
fn totp_001_code_ready_after_login_fill() {
    let v = MemVault::default();
    let b = SimBrowser::new(SimPage::login("https://bank.com/login", 0));
    bank_fill(&mut engine(), &v, &b);
    let expected = wardenfill_e2e::totp::code(BANK_TOTP_SECRET, b_unix(&b));
    let s = b.state.borrow();
    assert_eq!(s.clipboard, Some((expected, Duration::from_secs(30))));
    assert!(s.notices.iter().any(|n| n.contains("one-time code")));
}

#[test]
fn totp_001_no_code_copied_when_turned_off() {
    let v = MemVault::default();
    let b = SimBrowser::new(SimPage::login("https://bank.com/login", 0));
    let mut e = engine();
    e.settings.copy_totp_after_fill = false;
    bank_fill(&mut e, &v, &b);
    assert_eq!(b.state.borrow().clipboard, None);
}

#[test]
fn totp_002_clipboard_clear_after_30s_requested() {
    let v = MemVault::default();
    let b = SimBrowser::new(SimPage::login("https://bank.com/login", 0));
    bank_fill(&mut engine(), &v, &b);
    assert_eq!(
        b.state.borrow().clipboard.as_ref().map(|c| c.1),
        Some(Duration::from_secs(30))
    );
}

#[test]
fn totp_010_hotkey_on_otp_field() {
    let v = MemVault::default();
    let mut e = engine();
    let b = SimBrowser::new(SimPage::login("https://bank.com/login", 0));
    bank_fill(&mut e, &v, &b);
    b.navigate(SimPage::new(
        "https://bank.com/otp",
        vec![SimField::otp("code")],
        0,
    ));
    b.advance(Duration::from_secs(5));
    v.unix_time.set(b_unix(&b));
    let p = SimPicker::escape();
    let out = e.on_hotkey(&b, &v, &p);
    assert_eq!(out, FillOutcome::CodeFilled { id: "bank".into() });
    assert_eq!(p.shown(), 0);
    assert_eq!(
        b.value("code"),
        wardenfill_e2e::totp::code(BANK_TOTP_SECRET, b_unix(&b))
    );
}

#[test]
fn totp_011_code_about_to_expire() {
    let v = MemVault::default();
    let mut e = engine();
    let b = SimBrowser::new(SimPage::login("https://bank.com/login", 0));
    bank_fill(&mut e, &v, &b);
    b.navigate(SimPage::new(
        "https://bank.com/otp",
        vec![SimField::otp("code")],
        0,
    ));
    b.set_unix_offset(28); // 2 s left in the period
    let before = b_unix(&b);
    // The vault answers with the code for whatever time it is when asked.
    struct Clocked<'a>(&'a MemVault, &'a SimBrowser);
    impl wardenfill_core::vault::Vault for Clocked<'_> {
        fn status(
            &self,
        ) -> Result<wardenfill_core::vault::VaultStatus, wardenfill_core::vault::VaultError>
        {
            self.0.status()
        }
        fn unlock(&self) -> Result<(), wardenfill_core::vault::VaultError> {
            self.0.unlock()
        }
        fn lock(&self) -> Result<(), wardenfill_core::vault::VaultError> {
            self.0.lock()
        }
        fn sync(&self) -> Result<(), wardenfill_core::vault::VaultError> {
            self.0.sync()
        }
        fn list(
            &self,
        ) -> Result<Vec<wardenfill_core::LoginMeta>, wardenfill_core::vault::VaultError> {
            self.0.list()
        }
        fn secret(
            &self,
            id: &str,
        ) -> Result<wardenfill_core::vault::LoginSecret, wardenfill_core::vault::VaultError>
        {
            self.0.secret(id)
        }
        fn totp(
            &self,
            id: &str,
        ) -> Result<zeroize::Zeroizing<String>, wardenfill_core::vault::VaultError> {
            self.0.unix_time.set(b_unix(self.1));
            self.0.totp(id)
        }
    }
    let out = e.on_hotkey(&b, &Clocked(&v, &b), &SimPicker::escape());
    assert_eq!(out, FillOutcome::CodeFilled { id: "bank".into() });
    let after = b_unix(&b);
    assert!(after / 30 > before / 30, "waited into the next period");
    assert_eq!(
        b.value("code"),
        wardenfill_e2e::totp::code(BANK_TOTP_SECRET, after)
    );
}

#[test]
fn totp_012_different_site_opens_picker() {
    let v = MemVault::default();
    let mut e = engine();
    let b = SimBrowser::new(SimPage::login("https://bank.com/login", 0));
    bank_fill(&mut e, &v, &b);
    b.navigate(SimPage::new(
        "https://accounts.google.com/otp",
        vec![SimField::otp("code")],
        0,
    ));
    let p = SimPicker::escape();
    e.on_hotkey(&b, &v, &p);
    assert_eq!(p.shown(), 1);
    assert_eq!(p.last_request().items[0].id, "google");
    assert_eq!(b.value("code"), "");
}

// ---------- menu-bar-app (engine side) ----------

#[test]
fn app_012_permission_page_of_this_macos() {
    for (macos, page) in [
        ((26, 4), "Privacy & Security > Accessibility"),
        ((27, 2), "Privacy & Security > Accessibility"),
        ((27, 3), "System & App Protection Override"),
        ((28, 0), "System & App Protection Override"),
    ] {
        let b = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
        b.with(|s| {
            s.accessibility = false;
            s.macos = macos;
        });
        let out = engine().on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
        assert!(
            matches!(out, FillOutcome::Refused(ref m) if m.contains(page)),
            "{macos:?}: {out:?}"
        );
        assert_eq!(b.typed_total(), "");
    }
}

#[test]
fn app_010_accessibility_missing() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0));
    b.with(|s| s.accessibility = false);
    let p = SimPicker::preselected();
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("Accessibility")),
        "{out:?}"
    );
    assert_eq!(b.typed_total(), "");
    assert_eq!(p.shown(), 0);
}

#[test]
fn app_011_automation_denied_for_orion() {
    // With the page URL from Accessibility only, the picker names Orion and
    // the pane, and the fill needs a confirm.
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0));
    b.with(|s| s.script = ScriptMode::Denied);
    let p = SimPicker::preselected().confirming(false);
    let out = engine().on_hotkey(&b, &MemVault::default(), &p);
    assert_eq!(out, FillOutcome::Cancelled);
    let notes = p.last_request().notes;
    assert!(
        notes
            .iter()
            .any(|n| n.contains("Automation for Orion is off")
                && n.contains("Privacy & Security > Automation")),
        "{notes:?}"
    );
    assert_eq!(b.typed_total(), "");

    // With no URL from Accessibility either, the notice says the same.
    b.with(|s| s.ax_url_available = false);
    let out = engine().on_hotkey(&b, &MemVault::default(), &SimPicker::preselected());
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("Automation for Orion is off")),
        "{out:?}"
    );
}

// ---------- vault-access (engine side, in-memory) ----------

#[test]
fn vault_021_unlock_cancelled_in_memory() {
    let b = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0));
    let v = MemVault::locked();
    v.unlock_succeeds.set(false);
    let p = SimPicker::preselected();
    let out = engine().on_hotkey(&b, &v, &p);
    assert_eq!(out, FillOutcome::Refused("Vault locked".into()));
    assert_eq!(b.typed_total(), "");
    assert_eq!(p.shown(), 0);
}
