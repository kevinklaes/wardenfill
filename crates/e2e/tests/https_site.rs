//! The product's own matching and page rules, run against the hosts of the
//! HTTPS test site (`e2e/fixture-site/site.json`) with the simulated browser
//! and the in-memory vault. `scripts/tests/test_https_site.py` tests the site
//! itself; real browsers are Tier B.

use serde::Deserialize;
use wardenfill_core::engine::FillOutcome;
use wardenfill_e2e::fixtures::{fixture, mt, BANK_TOTP_SECRET};
use wardenfill_e2e::memvault::MemVault;
use wardenfill_e2e::sim::{test_engine, SimBrowser, SimPage, SimPicker};

#[derive(Deserialize)]
struct Site {
    port: u16,
    login: String,
    frame: String,
    lookalike: String,
}

fn site() -> Site {
    serde_json::from_str(include_str!("../../../e2e/fixture-site/site.json")).expect("site.json")
}

impl Site {
    fn url(&self, host: &str, path: &str) -> String {
        format!("https://{host}:{}{path}", self.port)
    }
}

#[test]
fn match_001_login_host_of_the_test_site() {
    let s = site();
    let b = SimBrowser::new(SimPage::login(&s.url(&s.login, "/simple"), 0));
    let p = SimPicker::pick_id("https");
    let out = test_engine().on_hotkey(&b, &MemVault::default(), &p);
    assert!(
        matches!(out, FillOutcome::Filled { ref id, .. } if id == "https"),
        "{out:?}"
    );
    let r = p.last_request();
    assert_eq!(r.host, s.login);
    let row = r.items.iter().find(|i| i.id == "https").expect("offered");
    assert!(row.matched);
    assert!(p.confirms.borrow().is_empty(), "a match needs no confirm");
    assert_eq!(b.value("username"), fixture("https").username.unwrap());
    assert_eq!(b.value("password"), fixture("https").password.unwrap());
}

#[test]
fn match_010_lookalike_host_of_the_test_site() {
    let s = site();
    assert!(s.lookalike.contains(&s.login), "it has to look alike");
    let b = SimBrowser::new(SimPage::login(&s.url(&s.lookalike, "/simple"), 0));
    let p = SimPicker::pick_id("https").confirming(false);
    let out = test_engine().on_hotkey(&b, &MemVault::default(), &p);
    assert_eq!(out, FillOutcome::Cancelled);
    let r = p.last_request();
    assert_eq!(r.host, s.lookalike);
    assert!(r.items.iter().all(|i| !i.matched), "{:?}", r.items);
    assert_eq!(r.preselect, None);
    assert_eq!(
        p.confirms.borrow().as_slice(),
        [format!(
            "This login isn't saved for {}. Fill anyway?",
            s.lookalike
        )]
    );
    assert_eq!(b.typed_total(), "");
}

#[test]
fn ctx_020_cross_origin_frame_of_the_test_site() {
    let s = site();
    let b = SimBrowser::new(
        SimPage::login(&s.url(&s.login, "/iframe-cross"), 0).in_frame(&s.url(&s.frame, "/frame")),
    );
    let p = SimPicker::pick_id("https").confirming(true);
    let out = test_engine().on_hotkey(&b, &MemVault::default(), &p);
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains(&s.frame) && m.contains(&s.login)),
        "{out:?}"
    );
    assert_eq!(p.shown(), 0);
    assert_eq!(b.typed_total(), "");
}

#[test]
fn test_site_logins_point_to_the_login_host() {
    let saved = format!("https://{}", site().login);
    for key in ["https", "https_totp", "https_keyboards"] {
        let l = fixture(key);
        assert_eq!(l.uris, [(saved.as_str(), mt::DEFAULT)], "{key}");
        assert!(l.password.unwrap().contains("wfsecret-"), "{key}");
    }
    assert!(fixture("https_totp")
        .totp
        .unwrap()
        .contains(BANK_TOTP_SECRET));
}
