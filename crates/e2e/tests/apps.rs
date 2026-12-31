//! Acceptance tests for more browsers and native apps (change
//! add-more-browsers-and-apps): the whole flow against a simulated browser
//! or app and the fixture vault. Test names start with the scenario ID.

use wardenfill_core::apps::{known_apps, KnownApp, BROWSERS};
use wardenfill_core::engine::{Engine, FillOutcome};
use wardenfill_core::platform::Signer;
use wardenfill_e2e::fixtures::fixture;
use wardenfill_e2e::memvault::MemVault;
use wardenfill_e2e::sim::{test_engine, ScriptMode, SimBrowser, SimPage, SimPicker};

const SLACK: &str = "com.tinyspeck.slackmacgap";
const DISCORD: &str = "com.hnc.Discord";

fn pw(key: &str) -> &'static str {
    fixture(key).password.unwrap()
}

fn user(key: &str) -> &'static str {
    fixture(key).username.unwrap()
}

fn fresh_engine() -> Engine {
    let mut e = test_engine();
    e.set_pins(Default::default());
    e
}

// ---------- browsers ----------

#[test]
fn ctx_042_every_supported_browser_fills() {
    for b in BROWSERS {
        for id in b.bundle_ids {
            let sim = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0))
                .with_app(id, b.name);
            let out =
                test_engine().on_hotkey(&sim, &MemVault::default(), &SimPicker::preselected());
            assert!(
                matches!(out, FillOutcome::Filled { .. }),
                "{} ({id}): {out:?}",
                b.name
            );
            assert_eq!(sim.value("password"), pw("google"), "{id}");
        }
    }
}

#[test]
fn ctx_042_cross_origin_frames_refused_in_every_browser() {
    for b in BROWSERS {
        let sim = SimBrowser::new(
            SimPage::login("https://shop.example.net/", 1).in_frame("https://auth.vendor.com/"),
        )
        .with_app(b.bundle_ids[0], b.name);
        let out = test_engine().on_hotkey(&sim, &MemVault::default(), &SimPicker::preselected());
        assert!(
            matches!(out, FillOutcome::Refused(ref m) if m.contains("auth.vendor.com")),
            "{}: {out:?}",
            b.name
        );
        assert_eq!(sim.typed_total(), "", "{}", b.name);
    }
}

#[test]
fn ctx_040_browser_without_applescript_uses_accessibility_url() {
    // Firefox has no AppleScript tab URL. Even if a script answered with
    // another site, it isn't asked.
    let sim = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0))
        .with_app("org.mozilla.firefox", "Firefox");
    sim.with(|s| s.script = ScriptMode::Url("https://evil.example/".into()));
    let p = SimPicker::preselected();
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &p);
    assert!(matches!(out, FillOutcome::Filled { .. }), "{out:?}");
    assert!(p.confirms.borrow().is_empty(), "no extra confirm");
    assert!(
        p.last_request().notes.is_empty(),
        "{:?}",
        p.last_request().notes
    );
}

#[test]
fn ctx_041_browser_without_applescript_and_no_accessibility_url() {
    let sim = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0))
        .with_app("org.mozilla.firefox", "Firefox");
    sim.with(|s| s.ax_url_available = false);
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &SimPicker::preselected());
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("Couldn't read the page address from Firefox")),
        "{out:?}"
    );
    assert_eq!(sim.typed_total(), "");
}

#[test]
fn ctx_043_disabled_app_is_left_alone() {
    let sim = SimBrowser::new(SimPage::login("https://accounts.google.com/signin", 0))
        .with_app("com.google.Chrome", "Google Chrome");
    let mut e = test_engine();
    e.settings.disabled_apps = vec!["com.google.chrome".into()];
    let out = e.on_hotkey(&sim, &MemVault::default(), &SimPicker::preselected());
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("isn't supported")),
        "{out:?}"
    );
    assert_eq!(sim.typed_total(), "");
}

// ---------- native apps ----------

#[test]
fn native_001_app_login_fills_without_confirm() {
    let sim = SimBrowser::new(SimPage::native_login(0)).with_app(SLACK, "Slack");
    let p = SimPicker::preselected();
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &p);
    assert!(
        matches!(out, FillOutcome::Filled { ref id, .. } if id == "slack_app"),
        "{out:?}"
    );
    assert!(p.confirms.borrow().is_empty());
    assert_eq!(p.last_request().host, "the Slack app");
    assert_eq!(sim.value("username"), user("slack_app"));
    assert_eq!(sim.value("password"), pw("slack_app"));
}

#[test]
fn native_001_app_login_not_offered_on_web_pages() {
    let sim = SimBrowser::new(SimPage::login("https://slack.com/signin", 0));
    let p = SimPicker::escape();
    test_engine().on_hotkey(&sim, &MemVault::default(), &p);
    assert!(p
        .last_request()
        .items
        .iter()
        .all(|i| i.id != "slack_app" || !i.matched));
}

#[test]
fn native_002_ios_app_uri_matches_same_bundle_id() {
    let sim = SimBrowser::new(SimPage::native_login(1)).with_app("us.zoom.xos", "zoom.us");
    let p = SimPicker::preselected();
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &p);
    assert!(
        matches!(out, FillOutcome::Filled { ref id, .. } if id == "zoom_ios"),
        "{out:?}"
    );
    assert_eq!(sim.value("password"), pw("zoom_ios"));
    assert!(p.confirms.borrow().is_empty());
}

#[test]
fn native_003_unknown_app_refused() {
    let sim = SimBrowser::new(SimPage::native_login(0)).with_app("com.example.someapp", "Some App");
    let p = SimPicker::preselected();
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &p);
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("Some App isn't supported")),
        "{out:?}"
    );
    assert_eq!(p.shown(), 0);
    assert_eq!(sim.typed_total(), "");
}

#[test]
fn native_004_user_added_app() {
    let sim = SimBrowser::new(SimPage::native_login(0)).with_app("com.example.someapp", "Some App");
    let mut e = test_engine();
    e.settings.extra_apps = vec![KnownApp {
        name: "Some App".into(),
        bundle_ids: vec!["com.example.someapp".into()],
        domains: vec!["discord.com".into()],
    }];
    e.pin_signer("com.example.someapp", "team:SIMTEAM");
    let p = SimPicker::pick_id("discord_web").confirming(true);
    let out = e.on_hotkey(&sim, &MemVault::default(), &p);
    assert!(
        matches!(out, FillOutcome::Filled { ref id, .. } if id == "discord_web"),
        "{out:?}"
    );
}

#[test]
fn native_010_web_domain_login_offered_with_confirm() {
    let sim = SimBrowser::new(SimPage::native_login(0)).with_app(DISCORD, "Discord");
    let p = SimPicker::pick_id("discord_web").confirming(false);
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &p);
    assert_eq!(out, FillOutcome::Cancelled);
    let r = p.last_request();
    assert_eq!(
        r.items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
        ["discord_web"]
    );
    assert!(
        r.notes
            .iter()
            .any(|n| n.contains("No login is saved for the Discord app")
                && n.contains("discord.com")),
        "{:?}",
        r.notes
    );
    assert_eq!(
        p.confirms.borrow().as_slice(),
        ["This login isn't saved for the Discord app. Fill anyway?"]
    );
    assert_eq!(sim.typed_total(), "");

    let p = SimPicker::pick_id("discord_web").confirming(true);
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &p);
    assert!(matches!(out, FillOutcome::Filled { .. }), "{out:?}");
    assert_eq!(sim.value("password"), pw("discord_web"));
}

#[test]
fn native_011_no_login_for_app_or_domains_searches_all() {
    let sim = SimBrowser::new(SimPage::native_login(0)).with_app("com.spotify.client", "Spotify");
    let p = SimPicker::escape();
    test_engine().on_hotkey(&sim, &MemVault::default(), &p);
    let r = p.last_request();
    assert!(r.items.len() > 5 && r.items.iter().all(|i| !i.matched));
    assert_eq!(r.preselect, None);
    assert!(r.notes.iter().any(|n| n.contains("Search all logins")));
}

#[test]
fn native_012_never_rule_on_app_uri_checked_before_typing() {
    let sim =
        SimBrowser::new(SimPage::native_login(0)).with_app("com.getdropbox.dropbox", "Dropbox");
    let p = SimPicker::pick_id("never_app").confirming(false);
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &p);
    assert_eq!(out, FillOutcome::Cancelled);
    assert!(
        p.confirms.borrow()[0].contains("isn't saved for the Dropbox app"),
        "{:?}",
        p.confirms.borrow()
    );
    assert_eq!(sim.typed_total(), "");
}

#[test]
fn native_020_first_fill_asks_to_allow_signer_once() {
    let mut e = fresh_engine();
    let sim = SimBrowser::new(SimPage::native_login(0)).with_app(SLACK, "Slack");

    let p = SimPicker::preselected().confirming(false);
    assert_eq!(
        e.on_hotkey(&sim, &MemVault::default(), &p),
        FillOutcome::Cancelled
    );
    assert!(
        p.confirms.borrow()[0].contains("First fill into Slack")
            && p.confirms.borrow()[0].contains("SIMTEAM")
    );
    assert_eq!(p.shown(), 0);
    assert_eq!(sim.typed_total(), "");
    assert!(e.pins().is_empty());

    let p = SimPicker::preselected().confirming(true);
    assert!(matches!(
        e.on_hotkey(&sim, &MemVault::default(), &p),
        FillOutcome::Filled { .. }
    ));
    assert!(e.take_pins_changed());
    assert_eq!(
        e.pins().get(SLACK).map(String::as_str),
        Some("team:SIMTEAM")
    );

    // The next fill doesn't ask.
    let sim = SimBrowser::new(SimPage::native_login(0)).with_app(SLACK, "Slack");
    let p = SimPicker::preselected();
    assert!(matches!(
        e.on_hotkey(&sim, &MemVault::default(), &p),
        FillOutcome::Filled { .. }
    ));
    assert!(p.confirms.borrow().is_empty());
}

#[test]
fn native_020_browsers_are_checked_too() {
    let mut e = fresh_engine();
    let sim = SimBrowser::new(SimPage::login("https://accounts.google.com/", 0));
    let p = SimPicker::preselected().confirming(false);
    assert_eq!(
        e.on_hotkey(&sim, &MemVault::default(), &p),
        FillOutcome::Cancelled
    );
    assert!(p.confirms.borrow()[0].contains("First fill into Orion"));
}

#[test]
fn native_021_changed_signer_refused() {
    let mut e = fresh_engine();
    e.pin_signer(SLACK, "team:SIMTEAM");
    let sim = SimBrowser::new(SimPage::native_login(0)).with_app(SLACK, "Slack");
    sim.with(|s| s.signer = Signer::Team("IMPOSTOR".into()));
    let p = SimPicker::preselected().confirming(true);
    let out = e.on_hotkey(&sim, &MemVault::default(), &p);
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("IMPOSTOR") && m.contains("SIMTEAM")),
        "{out:?}"
    );
    assert_eq!(p.shown(), 0);
    assert!(p.confirms.borrow().is_empty());
    assert_eq!(sim.typed_total(), "");
}

#[test]
fn native_022_unsigned_or_ad_hoc_refused() {
    for signer in [
        Signer::Unsigned,
        Signer::AdHoc,
        Signer::Unknown("couldn't read".into()),
    ] {
        let mut e = fresh_engine();
        let sim = SimBrowser::new(SimPage::native_login(0)).with_app(SLACK, "Slack");
        sim.with(|s| s.signer = signer.clone());
        let p = SimPicker::preselected().confirming(true);
        let out = e.on_hotkey(&sim, &MemVault::default(), &p);
        assert!(
            matches!(out, FillOutcome::Refused(ref m) if m.contains("isn't signed by an identified developer")),
            "{signer:?}: {out:?}"
        );
        assert_eq!(sim.typed_total(), "");
        assert!(e.pins().is_empty());
    }
}

#[test]
fn native_030_login_page_inside_app_needs_confirm() {
    // A sign-in page shown in the app's own web view.
    let sim = SimBrowser::new(SimPage::login("https://discord.com/login", 0))
        .with_app(DISCORD, "Discord");
    let p = SimPicker::preselected().confirming(false);
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &p);
    assert_eq!(out, FillOutcome::Cancelled);
    let r = p.last_request();
    assert_eq!(r.host, "discord.com");
    assert_eq!(r.items[0].id, "discord_web");
    assert!(r.items[0].matched);
    assert!(p.confirms.borrow()[0].contains("couldn't be confirmed"));
    assert_eq!(sim.typed_total(), "");

    let p = SimPicker::preselected().confirming(true);
    assert!(matches!(
        test_engine().on_hotkey(&sim, &MemVault::default(), &p),
        FillOutcome::Filled { .. }
    ));
    assert_eq!(sim.value("password"), pw("discord_web"));
}

#[test]
fn native_031_cross_origin_frame_inside_app_refused() {
    let sim = SimBrowser::new(
        SimPage::login("https://discord.com/", 1).in_frame("https://evil.example/"),
    )
    .with_app(DISCORD, "Discord");
    let out = test_engine().on_hotkey(
        &sim,
        &MemVault::default(),
        &SimPicker::preselected().confirming(true),
    );
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("evil.example")),
        "{out:?}"
    );
    assert_eq!(sim.typed_total(), "");
}

#[test]
fn native_032_plain_http_page_inside_app_refused() {
    let sim =
        SimBrowser::new(SimPage::login("http://discord.com/login", 0)).with_app(DISCORD, "Discord");
    let out = test_engine().on_hotkey(
        &sim,
        &MemVault::default(),
        &SimPicker::preselected().confirming(true),
    );
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("isn't a secure")),
        "{out:?}"
    );
    assert_eq!(sim.typed_total(), "");
}

#[test]
fn native_040_password_field_in_app() {
    let sim = SimBrowser::new(SimPage::native_login(1)).with_app(SLACK, "Slack");
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &SimPicker::preselected());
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
    assert_eq!(sim.value("username"), "");
}

#[test]
fn native_041_focus_stolen_in_app() {
    let sim = SimBrowser::new(SimPage::native_login(1)).with_app(SLACK, "Slack");
    sim.with(|s| s.steal_focus_after = Some(3));
    let out = test_engine().on_hotkey(&sim, &MemVault::default(), &SimPicker::preselected());
    assert_eq!(
        out,
        FillOutcome::Stopped("Fill stopped: focus changed.".into())
    );
    assert_eq!(sim.value("search"), "");
}

#[test]
fn app_list_has_about_two_dozen_apps() {
    let apps = known_apps();
    assert!(apps.len() >= 20, "{}", apps.len());
    assert!(apps.iter().all(|a| !a.bundle_ids.is_empty()));
}
