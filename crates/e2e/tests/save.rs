//! Engine acceptance tests for saving a login: the whole run against a
//! simulated browser, the real models of the windows and a vault in memory
//! that can fail in every way. `tier_a_save.rs` has the real clients.
//!
//! Test names start with the spec scenario they cover. Every run goes through
//! `run`, which checks what holds for all of them.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use wardenfill_core::card::FieldHints;
use wardenfill_core::engine::{Engine, FillOutcome, PageFill, SaveOutcome};
use wardenfill_core::matching::MatchType;
use wardenfill_core::page::PageUrl;
use wardenfill_core::platform::{FieldKind, Signer};
use wardenfill_core::save::{Generate, PasswordWay, SaveAnswer, SaveKind, CURRENT_PASSWORD_HINT};
use wardenfill_core::save_model::Key;
use wardenfill_core::settings::Settings;
use wardenfill_core::vault::EditBlock;
use wardenfill_e2e::savevault::{OnWrite, SaveVault, Stored, Write};
use wardenfill_e2e::sim::{
    other_app, test_engine, Press, ScriptMode, SimBrowser, SimField, SimPage, SimPicker, SimSaveUi,
    Window, ORION,
};

const SHOP: &str = "https://shop.example.com/join?token=abc#x";
const ORIGIN: &str = "https://shop.example.com";
const NEW: &str = "wfsecret-new";
const OLD: &str = "wfsecret-old";

const ESCAPE: Press = Press::Key(Key::Escape);
const RETURN: Press = Press::Key(Key::Return);
const MINUTE: Duration = Duration::from_secs(60);

/// A sign-up page with the focus in the password field.
fn signup(url: &str) -> SimPage {
    SimPage::new(
        url,
        vec![
            SimField::text("username"),
            SimField::password("password"),
            SimField::password("repeat"),
            SimField::button("submit"),
        ],
        1,
    )
}

fn browser(url: &str) -> SimBrowser {
    SimBrowser::new(signup(url))
}

/// A login of the shop with the username `alice`.
fn alice(id: &str) -> Stored {
    Stored::new(id, ORIGIN, Some("alice"), OLD)
}

fn save(b: &SimBrowser, v: &SaveVault, ui: &SimSaveUi) -> SaveOutcome {
    run(&mut test_engine(), b, v, ui, &SimPicker::escape())
}

/// One run, and what has to be true after each.
fn run(
    e: &mut Engine,
    b: &SimBrowser,
    v: &SaveVault,
    ui: &SimSaveUi,
    picker: &SimPicker,
) -> SaveOutcome {
    let url = b.with(|s| s.page.url.clone());
    // An app's own fields have no address, and nothing is saved for them.
    let host = PageUrl::parse(&url).map_or(String::new(), |u| u.host());
    let earlier_notices = b.with(|s| s.notices.len());
    let content_reads = b.with(|s| s.content_reads);
    let out = e.on_save(b, v, picker, ui);

    // What is in a password field of the page is never asked for.
    assert_eq!(b.with(|s| s.content_reads), content_reads);

    // No write without a confirm that has the host and the username, and
    // never two.
    let writes = v.writes();
    assert!(writes.len() <= 1, "{writes:?}");
    if let Some(write) = writes.first() {
        let agreed = ui.agreed.borrow();
        let (confirm, answer) = agreed
            .iter()
            .rfind(|(c, _)| c.kind != SaveKind::Site)
            .expect("a write without a confirm");
        assert_eq!(confirm.host, host);
        assert_eq!(confirm.username.as_deref(), ui.username());
        let question = confirm.question();
        assert!(question.contains(&host), "{question}");
        assert!(question.contains(ui.username().unwrap_or("no username")));
        match write {
            Write::Add { name, username, .. } => {
                assert_eq!(*answer, SaveAnswer::New);
                assert_eq!(*name, confirm.new_name());
                assert_eq!(username.as_deref(), ui.username());
            }
            Write::SetPassword { .. } => {
                assert_eq!(*answer, SaveAnswer::Update);
                assert!(matches!(confirm.kind, SaveKind::Update { .. }));
            }
        }
    }
    let may_have_saved = matches!(
        out,
        SaveOutcome::Saved { .. }
            | SaveOutcome::Updated { .. }
            | SaveOutcome::NotSaved
            | SaveOutcome::CheckEntry { .. }
            | SaveOutcome::Uncertain { .. }
    );
    assert_eq!(may_have_saved, !writes.is_empty(), "{out:?}");

    // The client never had to ask the user for anything in between.
    assert_eq!(v.dialogs(), 0, "a dialog of the client opened");

    // One notice, or none after a cancel, and nothing secret in it.
    let notices = b.with(|s| s.notices.split_off(earlier_notices));
    let expected = usize::from(out != SaveOutcome::Cancelled);
    assert_eq!(notices.len(), expected, "{out:?}: {notices:?}");
    for notice in &notices {
        for secret in ["wfsecret", "wfnote", "wfclient"] {
            assert!(!notice.contains(secret), "{notice}");
        }
    }
    b.with(|s| s.notices.extend(notices));

    // Into the page goes a saved, generated password only, with one Tab.
    let page = page_fill(&out);
    if page == PageFill::NotMeant || !ui.generates() {
        assert_eq!(page, PageFill::NotMeant);
        assert_eq!(b.typed_total(), "");
    }
    let tabbed = matches!(page, PageFill::Both | PageFill::FirstOnly);
    b.with(|s| {
        assert!(s.tabs <= 1);
        assert!(s.tabs == 1 || !tabbed);
        assert!(s.tabs == 0 || page != PageFill::NotMeant);
        assert_eq!(s.returns, 0);
        assert!(s.clipboard.is_none());
    });
    out
}

/// What went into the page. Nothing if the login wasn't saved.
fn page_fill(out: &SaveOutcome) -> PageFill {
    match out {
        SaveOutcome::Saved { page, .. } | SaveOutcome::Updated { page, .. } => *page,
        _ => PageFill::NotMeant,
    }
}

#[track_caller]
fn assert_refused(out: &SaveOutcome, says: &str) {
    let SaveOutcome::Refused(why) = out else {
        panic!("{out:?}");
    };
    assert!(why.contains(says), "{why}");
    assert!(why.to_lowercase().contains("nothing was saved"), "{why}");
}

#[track_caller]
fn assert_saved(out: &SaveOutcome) {
    assert!(matches!(out, SaveOutcome::Saved { .. }), "{out:?}");
}

#[track_caller]
fn assert_updated(out: &SaveOutcome) {
    assert!(matches!(out, SaveOutcome::Updated { .. }), "{out:?}");
}

/// The run is refused before any window, without an unlock or a sync.
#[track_caller]
fn assert_no_window(b: &SimBrowser, says: &str) {
    let v = SaveVault::new([alice("a")]);
    let ui = SimSaveUi::typing(b, "alice", NEW);
    assert_refused(&save(b, &v, &ui), says);
    assert_eq!(ui.windows(), []);
}

// ---------- only on request ----------

#[test]
fn save_001_nothing_by_itself() {
    let b = SimBrowser::new(SimPage::login("https://shop.example.com/login", 0));
    b.with(|s| {
        s.page.fields[0].value = "alice".into();
        s.page.fields[1].value = NEW.into();
    });
    let v = SaveVault::new([]);
    b.submit();
    b.navigate(signup(SHOP));
    // Neither on the next press of the hotkey, which has nothing to fill.
    let picker = SimPicker::escape();
    test_engine().on_hotkey(&b, &v, &picker);
    assert!(b.with(|s| s.notices.is_empty()));
    assert!(picker.confirms.borrow().is_empty());
    assert_eq!(v.writes(), []);
    assert_eq!(v.server(), []);
}

#[test]
fn save_002_the_hotkey_still_opens_the_picker_on_a_sign_up_page() {
    for focus in [0, 1] {
        let mut page = signup(SHOP);
        page.focus = Some(focus);
        let b = SimBrowser::new(page);
        let v = SaveVault::new([alice("a")]);
        let picker = SimPicker::preselected();
        test_engine().on_hotkey(&b, &v, &picker);
        assert_eq!(picker.last_request().host, "shop.example.com");
        assert_eq!(b.value("password"), OLD);
        assert_eq!(v.writes(), []);
        assert_eq!(v.server(), [alice("a")]);
    }
}

// ---------- pages ----------

#[test]
fn save_010_a_page_without_https() {
    let b = browser("http://shop.example.com/join");
    assert_no_window(&b, "shop.example.com isn't a secure (https) page");
}

#[test]
fn save_011_an_allowlisted_http_host() {
    let b = browser("http://router.lan/setup");
    let v = SaveVault::new([]);
    let ui = SimSaveUi::typing(&b, "admin", NEW);
    let mut e = test_engine();
    e.settings.http_allowlist = vec!["router.lan".into()];
    let out = run(&mut e, &b, &v, &ui, &SimPicker::escape());
    assert_saved(&out);
    assert_eq!(ui.requests.borrow()[0].notes, ["Not encrypted"]);
    assert_eq!(v.server()[0].uris[0].0, "http://router.lan");
}

#[test]
fn save_012_loopback() {
    for (url, origin) in [
        ("http://localhost:8080/join", "http://localhost:8080"),
        ("http://127.0.0.1/join", "http://127.0.0.1"),
        ("http://[::1]:3000/join", "http://[::1]:3000"),
    ] {
        let b = browser(url);
        let v = SaveVault::new([]);
        let ui = SimSaveUi::typing(&b, "alice", NEW);
        assert_saved(&save(&b, &v, &ui));
        assert_eq!(ui.requests.borrow()[0].notes, ["Not encrypted"], "{url}");
        assert_eq!(v.server()[0].uris[0].0, origin);
    }
}

#[test]
fn save_013_a_form_in_another_sites_frame() {
    let page = signup(SHOP).in_frame("https://id.example.net/signup");
    let b = SimBrowser::new(page);
    assert_no_window(&b, "id.example.net, embedded in shop.example.com");
}

#[test]
fn save_014_an_address_that_cannot_be_confirmed() {
    let b = browser(SHOP);
    b.with(|s| s.script = ScriptMode::Url("https://evil.example/".into()));
    assert_no_window(&b, "two different sites");

    let b = browser(SHOP);
    b.with(|s| {
        s.ax_url_available = false;
        s.script = ScriptMode::Unavailable;
    });
    assert_no_window(&b, "Couldn't read the page address");
    b.with(|s| s.script = ScriptMode::Denied);
    assert_no_window(&b, "Automation for Orion is off");
}

#[test]
fn save_015_only_one_source_needs_a_confirm_first() {
    let only_page: fn(&SimBrowser) = |b| b.with(|s| s.script = ScriptMode::Unavailable);
    let only_script: fn(&SimBrowser) = |b| b.with(|s| s.ax_url_available = false);
    for one_source in [only_page, only_script] {
        for no in [ESCAPE, RETURN] {
            let b = browser(SHOP);
            one_source(&b);
            let v = SaveVault::new([]);
            let ui = SimSaveUi::typing(&b, "alice", NEW).pressing(Window::Site, &[no]);
            assert_eq!(save(&b, &v, &ui), SaveOutcome::Cancelled);
            assert_eq!(ui.windows(), [Window::Site]);
            assert!(ui.last_confirm().question().contains("shop.example.com"));
        }

        let b = browser(SHOP);
        one_source(&b);
        let v = SaveVault::new([]);
        let ui = SimSaveUi::typing(&b, "alice", NEW);
        assert_saved(&save(&b, &v, &ui));
        assert_eq!(ui.windows(), [Window::Site, Window::Form, Window::Confirm]);
        assert_eq!(ui.requests.borrow()[0].notes, ["Site not confirmed"]);
    }
}

#[test]
fn save_016_not_a_browser() {
    let slack = |page| SimBrowser::new(page).with_app("com.tinyspeck.slackmacgap", "Slack");
    let notes = browser(SHOP);
    notes.with(|s| s.app = Some(other_app("Notes")));
    let nothing = browser(SHOP);
    nothing.with(|s| s.app = None);
    for (b, says) in [
        (slack(SimPage::native_login(1)), "in a browser only"),
        // A web page inside the app.
        (slack(signup(SHOP)), "in a browser only"),
        (notes, "Notes isn't a supported browser"),
        (nothing, "No app is in front"),
    ] {
        // Not even an unlock.
        let v = SaveVault::new([]);
        v.set_locked(true);
        let ui = SimSaveUi::typing(&b, "alice", NEW);
        assert_refused(&save(&b, &v, &ui), says);
        assert_eq!(ui.windows(), []);
        assert_eq!(v.unlocks(), 0);
    }
}

#[test]
fn save_017_the_browsers_signature() {
    for (signer, says) in [
        (Signer::AdHoc, "isn't signed by an identified developer"),
        (Signer::Unsigned, "isn't signed by an identified developer"),
        (
            Signer::Unknown("no answer".into()),
            "isn't signed by an identified developer",
        ),
        (Signer::Team("IMPOSTOR".into()), "now signed by"),
    ] {
        let b = browser(SHOP);
        b.with(|s| s.signer = signer);
        assert_no_window(&b, says);
        assert!(!b.with(|s| s.notices.concat()).contains("filled"));
    }

    // A browser that nobody has allowed yet.
    for allowed in [false, true] {
        let b = browser(SHOP);
        let v = SaveVault::new([]);
        let ui = SimSaveUi::typing(&b, "alice", NEW);
        let picker = SimPicker::escape().confirming(allowed);
        let mut e = Engine::new(Settings::default());
        let out = run(&mut e, &b, &v, &ui, &picker);
        assert_eq!(picker.confirms.borrow().len(), 1);
        assert_eq!(e.take_pins_changed(), allowed);
        if allowed {
            assert_saved(&out);
            assert_eq!(e.pins()[&ORION.to_lowercase()], "team:SIMTEAM");
        } else {
            assert_eq!(out, SaveOutcome::Cancelled);
            assert_eq!(ui.windows(), []);
        }
    }
}

#[test]
fn save_018_no_focused_field() {
    // The page itself has the focus.
    let page = || SimPage::new(SHOP, vec![SimField::button("page")], 0);
    let b = SimBrowser::new(page());
    let v = SaveVault::new([]);
    let ui = SimSaveUi::typing(&b, "alice", NEW).keeping_way();
    assert_saved(&save(&b, &v, &ui));
    let request = ui.requests.borrow()[0].clone();
    assert_eq!(request.way, PasswordWay::Type);
    assert_eq!(request.generate, Generate::Allowed { will_fill: false });

    // A generated one is only saved.
    let b = SimBrowser::new(page());
    let v = SaveVault::new([]);
    let ui = SimSaveUi::generating(&b, "alice");
    assert_saved(&save(&b, &v, &ui));
    assert_eq!(b.typed_total(), "");

    // The focus in the address bar isn't on the page.
    let mut in_address_bar = page();
    in_address_bar.focus_in_chrome = true;
    assert_no_window(&SimBrowser::new(in_address_bar), "Click into the page");
}

#[test]
fn save_works_after_an_unlock_and_says_when_there_is_none() {
    let b = browser(SHOP);
    let v = SaveVault::new([]);
    v.set_locked(true);
    let ui = SimSaveUi::typing(&b, "alice", NEW);
    assert_saved(&save(&b, &v, &ui));
    assert_eq!(v.unlocks(), 1);

    let b = browser(SHOP);
    b.with(|s| s.accessibility = false);
    assert_no_window(&b, "needs Accessibility permission");
}

// ---------- closing without saving ----------

/// Two logins, so that every window opens.
fn two() -> SaveVault<'static> {
    SaveVault::new([alice("a"), alice("b")])
}

const FIRST_ROW: &[Press] = &[Press::Key(Key::Click(0))];

#[test]
fn save_024_cancel_in_any_window() {
    for window in [Window::Form, Window::Choice, Window::Confirm] {
        let b = browser(SHOP);
        let v = two();
        let ui = SimSaveUi::typing(&b, "alice", NEW)
            .pressing(Window::Choice, FIRST_ROW)
            .pressing(window, &[ESCAPE]);
        assert_eq!(save(&b, &v, &ui), SaveOutcome::Cancelled);
        assert_eq!(ui.windows().last(), Some(&window));
        assert_eq!(v.server(), two().server());
    }
}

#[test]
fn save_025_five_minutes_over_all_windows() {
    // A window that nobody answers.
    for window in [Window::Form, Window::Choice, Window::Confirm] {
        let b = browser(SHOP);
        let v = two();
        let ui = SimSaveUi::typing(&b, "alice", NEW)
            .pressing(Window::Choice, FIRST_ROW)
            .pressing(window, &[]);
        assert_refused(&save(&b, &v, &ui), "5 minutes");
        assert_eq!(ui.windows().last(), Some(&window));
    }

    // The time counts from the form on: 2 + 2 minutes are fine, 2 + 2 + 2
    // aren't, although no window was open that long.
    for (minutes, in_time) in [([2, 2, 0], true), ([2, 2, 2], false)] {
        let b = browser(SHOP);
        let v = two();
        let ui = SimSaveUi::typing(&b, "alice", NEW)
            .pressing(Window::Choice, FIRST_ROW)
            .while_open(|window| {
                b.advance(match window {
                    Window::Site => Duration::ZERO,
                    Window::Form => MINUTE * minutes[0],
                    Window::Choice => MINUTE * minutes[1],
                    Window::Confirm => MINUTE * minutes[2],
                })
            });
        let out = save(&b, &v, &ui);
        if in_time {
            assert_updated(&out);
        } else {
            assert_refused(&out, "5 minutes");
        }
    }

    // Also when the last sync takes that long.
    let b = browser(SHOP);
    let v = SaveVault::new([]).on_sync(|n| {
        if n == 2 {
            b.advance(5 * MINUTE)
        }
    });
    let ui = SimSaveUi::typing(&b, "alice", NEW);
    assert_refused(&save(&b, &v, &ui), "5 minutes");
}

#[test]
fn save_026_lock_and_sleep() {
    // Between the click in the menu and the start.
    let b = browser(SHOP);
    let v = two();
    v.set_locked(true);
    let ui = SimSaveUi::typing(&b, "alice", NEW);
    ui.interrupted.set(true);
    assert_refused(&save(&b, &v, &ui), "stopped by a lock");
    assert_eq!(ui.windows(), []);
    assert_eq!(v.unlocks(), 0);

    // While a window is open.
    for at in [Window::Site, Window::Form, Window::Choice, Window::Confirm] {
        let b = browser(SHOP);
        b.with(|s| s.script = ScriptMode::Unavailable);
        let v = two();
        let flag = Rc::new(Cell::new(false));
        let mut ui = SimSaveUi::typing(&b, "alice", NEW)
            .pressing(Window::Choice, FIRST_ROW)
            .while_open(|window| flag.set(window == at));
        ui.interrupted = flag.clone();
        assert_refused(&save(&b, &v, &ui), "stopped by a lock");
        assert_eq!(ui.windows().last(), Some(&at));
    }

    // While no window is open: before the form, and before the write.
    for (sync, windows) in [(1, vec![]), (2, vec![Window::Form, Window::Confirm])] {
        let b = browser(SHOP);
        let flag = Rc::new(Cell::new(false));
        let v = SaveVault::new([]).on_sync(|n| flag.set(n >= sync));
        let mut ui = SimSaveUi::typing(&b, "alice", NEW);
        ui.interrupted = flag.clone();
        assert_refused(&save(&b, &v, &ui), "stopped by a lock");
        assert_eq!(ui.windows(), windows);
    }
}

// ---------- new login or update ----------

#[test]
fn save_040_a_new_login() {
    let b = browser("https://shop.example.com:8443/join?token=abc#x");
    let other = Stored::new("o", "https://other.example.net", Some("alice"), OLD);
    let v = SaveVault::new([other.clone()]);
    let ui = SimSaveUi::typing(&b, " alice ", "#a b ");
    assert_eq!(
        save(&b, &v, &ui),
        SaveOutcome::Saved {
            id: "new-2".into(),
            host: "shop.example.com".into(),
            page: PageFill::NotMeant,
        }
    );
    let new = Stored {
        name: "shop.example.com".into(),
        ..Stored::new(
            "new-2",
            "https://shop.example.com:8443",
            Some("alice"),
            "#a b ",
        )
    };
    assert_eq!(v.server(), [other, new]);
    // The login of the other site wasn't even read.
    assert_eq!(v.reads(), ["new-2"]);
}

#[test]
fn save_040_a_generated_password_is_the_one_that_is_saved() {
    let b = browser(SHOP);
    let v = SaveVault::new([]);
    let ui = SimSaveUi::generating(&b, "alice").keeping_way();
    assert_saved(&save(&b, &v, &ui));
    let saved = v.server()[0].password.clone().unwrap();
    assert_eq!(saved.chars().count(), 20);
    assert!(!ui.last_confirm().question().contains(&saved));
}

#[test]
fn save_041_one_such_login_is_updated() {
    let b = browser(SHOP);
    let bob = Stored::new("b", ORIGIN, Some("bob"), OLD);
    let v = SaveVault::new([alice("a"), bob.clone()]);
    let ui = SimSaveUi::typing(&b, "alice", NEW);
    assert_eq!(
        save(&b, &v, &ui),
        SaveOutcome::Updated {
            id: "a".into(),
            entry: "Entry a".into(),
            page: PageFill::NotMeant,
        }
    );
    assert_eq!(ui.windows(), [Window::Form, Window::Confirm]);
    assert_eq!(ui.requests.borrow()[0].usernames, ["alice", "bob"]);
    assert_eq!(v.server()[0].password.as_deref(), Some(NEW));
    assert_eq!(v.server()[1], bob);
}

#[test]
fn save_042_several_such_logins() {
    let choosing = |presses: &[Press]| {
        let b = browser(SHOP);
        let v = two();
        let ui = SimSaveUi::typing(&b, "alice", NEW).pressing(Window::Choice, presses);
        let out = save(&b, &v, &ui);
        let choice = ui.choices.borrow()[0].clone();
        let ids: Vec<_> = choice.entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        (out, v.server(), ui.windows().len())
    };

    let (out, server, _) = choosing(&[Press::Key(Key::Click(1))]);
    assert_updated(&out);
    assert_eq!(server[0], alice("a"));
    assert_eq!(server[1].password.as_deref(), Some(NEW));

    // "A new login", after the two.
    let (out, server, _) = choosing(&[Press::Key(Key::Click(2))]);
    assert_saved(&out);
    assert_eq!(server[..2], [alice("a"), alice("b")]);
    assert_eq!(server[2].name, "shop.example.com");

    // Nothing is selected, so Return does nothing.
    let (out, server, windows) = choosing(&[RETURN, RETURN]);
    assert_refused(&out, "5 minutes");
    assert_eq!(server, two().server());
    assert_eq!(windows, 2);
}

#[test]
fn save_043_the_same_password_is_already_saved() {
    for block in [
        None,
        Some(EditBlock::OwnKey),
        Some(EditBlock::Organization),
        Some(EditBlock::Client),
        Some(EditBlock::Unknown),
    ] {
        let b = browser(SHOP);
        let entry = Stored {
            block,
            ..alice("a")
        };
        let v = SaveVault::new([entry.clone()]);
        let ui = SimSaveUi::typing(&b, "alice", OLD);
        let out = save(&b, &v, &ui);
        assert!(matches!(out, SaveOutcome::Already { .. }), "{out:?}");
        assert!(b.with(|s| s.notices[0].contains("Already saved: \"Entry a\"")));
        assert_eq!(ui.windows(), [Window::Form]);
        assert_eq!(v.server(), [entry]);
    }
    // Also for one that the user chose among several.
    let b = browser(SHOP);
    let v = two();
    let ui = SimSaveUi::typing(&b, "alice", OLD).pressing(Window::Choice, FIRST_ROW);
    let out = save(&b, &v, &ui);
    assert!(matches!(out, SaveOutcome::Already { .. }), "{out:?}");
}

#[test]
fn save_044_the_real_match_types_count() {
    let entry =
        |uri: &str, match_type| Stored::new("a", uri, Some("alice"), OLD).matching(match_type);
    let exact = MatchType::Exact;
    let regex = MatchType::RegularExpression;
    for (entry, offered) in [
        (entry("https://shop.example.com/login", exact), false),
        (entry(SHOP, exact), true),
        (entry("https://www.example.com", MatchType::Host), false),
        (entry("https://www.example.com", MatchType::Domain), true),
        (entry(ORIGIN, MatchType::Never), false),
        // The list doesn't say that these are regular expressions.
        (entry(r"^https://.*\.example\.com/", regex), true),
        (entry(r"^https://.*\.example\.org/", regex), false),
        (entry(r"^https://.*\.example\.com/", exact), false),
    ] {
        let b = browser(SHOP);
        let v = SaveVault::new([entry.clone()]);
        let ui = SimSaveUi::typing(&b, "alice", NEW);
        let out = save(&b, &v, &ui);
        if offered {
            assert_updated(&out);
        } else {
            assert_saved(&out);
            assert_eq!(ui.last_confirm().kind, SaveKind::New, "{entry:?}");
            assert_eq!(v.server()[0], entry);
        }
    }
}

#[test]
fn save_045_a_lookalike_host() {
    let page = "https://example.com.evil.test/join";
    let entry = Stored::new("a", "https://example.com", Some("alice"), OLD);
    // Nor one that can't be read, whose real rule nobody knows.
    for block in [None, Some(EditBlock::AsksPassword)] {
        let entry = Stored {
            block,
            ..entry.clone()
        };
        let b = browser(page);
        let v = SaveVault::new([entry.clone()]);
        let ui = SimSaveUi::typing(&b, "alice", NEW);
        assert_saved(&save(&b, &v, &ui));
        let confirm = ui.last_confirm();
        assert_eq!(confirm.kind, SaveKind::New);
        assert!(confirm.question().contains("example.com.evil.test"));
        assert!(ui.requests.borrow()[0].usernames.is_empty());
        assert_eq!(v.server()[0], entry);
    }
}

#[test]
fn save_046_letter_case_and_spaces_of_the_username() {
    let saved = Stored::new("a", "https://example.com", Some("alice@example.com"), OLD);
    let b = browser("https://www.example.com/password");
    let v = SaveVault::new([saved]);
    let ui = SimSaveUi::typing(&b, " Alice@Example.com ", NEW);
    assert_updated(&save(&b, &v, &ui));
    // The entry keeps its username.
    let after = v.server();
    assert_eq!(after[0].username.as_deref(), Some("alice@example.com"));

    // No username only matches none.
    let b = browser(SHOP);
    let v = SaveVault::new([alice("a"), Stored::new("n", ORIGIN, None, OLD)]);
    let ui = SimSaveUi::typing(&b, " ", NEW);
    let out = save(&b, &v, &ui);
    assert!(
        matches!(out, SaveOutcome::Updated { ref id, .. } if id == "n"),
        "{out:?}"
    );
}

#[test]
fn save_047_a_failed_sync() {
    let b = browser(SHOP);
    let v = SaveVault::new([]);
    v.set_offline(true);
    let ui = SimSaveUi::typing(&b, "alice", NEW);
    assert_refused(&save(&b, &v, &ui), "Couldn't sync");
    assert_eq!(ui.windows(), []);

    let b = browser(SHOP);
    let v = SaveVault::new([alice("a")]);
    let ui = SimSaveUi::typing(&b, "alice", NEW)
        .while_open(|window| v.set_offline(window == Window::Confirm));
    assert_refused(&save(&b, &v, &ui), "Couldn't sync");
    assert_eq!(v.server(), [alice("a")]);
}

#[test]
fn save_048_a_vault_that_locked_itself() {
    for at in [Window::Site, Window::Form, Window::Choice, Window::Confirm] {
        let b = browser(SHOP);
        b.with(|s| s.script = ScriptMode::Unavailable);
        let v = two();
        let ui = SimSaveUi::typing(&b, "alice", NEW)
            .pressing(Window::Choice, FIRST_ROW)
            .while_open(|window| {
                if window == at {
                    v.set_locked(true)
                }
            });
        let out = save(&b, &v, &ui);
        assert_refused(&out, "The vault was locked");
        assert_eq!(v.unlocks(), 0);
        assert!(v.is_locked());
        assert_eq!(v.server(), two().server());
    }
}

// ---------- the confirm ----------

#[test]
fn save_050_the_confirm_of_a_new_login() {
    for (username, says) in [("alice", "username alice"), ("", "no username")] {
        let b = browser(SHOP);
        let v = SaveVault::new([]);
        let ui = SimSaveUi::typing(&b, username, NEW);
        assert_saved(&save(&b, &v, &ui));
        let confirm = ui.last_confirm();
        assert_eq!(confirm.kind, SaveKind::New);
        assert_eq!(
            confirm.question(),
            format!("Save a new login for shop.example.com, {says}?")
        );
        assert_eq!(v.server()[0].username.as_deref(), ui.username());
    }
}

/// The warnings of the confirm for this entry.
fn warnings(entry: Stored, generate: bool) -> String {
    let b = browser(SHOP);
    let v = SaveVault::new([entry]);
    let ui = if generate {
        SimSaveUi::generating(&b, "alice")
    } else {
        SimSaveUi::typing(&b, "alice", NEW)
    };
    save(&b, &v, &ui);
    let confirm = ui.last_confirm();
    if matches!(confirm.kind, SaveKind::Update { .. }) {
        assert_eq!(
            confirm.question(),
            "Change the password of \"Entry a\" (shop.example.com, username alice)?"
        );
    }
    confirm.warnings().join(" ")
}

#[test]
fn save_051_the_confirm_of_an_update() {
    let says = warnings(alice("a"), false);
    assert!(says.contains("old password stays in the entry's history"));
    assert!(says.contains("passkey"));
    assert!(says.contains("autofill on page load"));
    assert!(!says.contains("current password"));

    let empty = Stored {
        password: None,
        ..alice("a")
    };
    let says = warnings(empty, false);
    assert!(!says.contains("history"));
    assert!(says.contains("passkey"));
}

#[test]
fn save_052_the_confirm_of_an_update_with_a_generated_password() {
    let says = warnings(alice("a"), true);
    assert!(says.starts_with("Fill the current password on the page first."));
}

#[test]
fn save_053_return_in_the_confirm_cancels() {
    for entries in [vec![], vec![alice("a")]] {
        let b = browser(SHOP);
        let v = SaveVault::new(entries.clone());
        let ui = SimSaveUi::typing(&b, "alice", NEW).pressing(Window::Confirm, &[RETURN]);
        assert_eq!(save(&b, &v, &ui), SaveOutcome::Cancelled);
        assert_eq!(ui.windows().last(), Some(&Window::Confirm));
        assert_eq!(v.server(), entries);
    }
}

const AS_NEW: &[Press] = &[Press::Button(SaveAnswer::New)];

#[test]
fn save_054_a_new_login_instead_of_an_update() {
    let b = browser(SHOP);
    let v = SaveVault::new([alice("a")]);
    let ui = SimSaveUi::typing(&b, "alice", NEW).pressing(Window::Confirm, AS_NEW);
    assert_saved(&save(&b, &v, &ui));
    let after = v.server();
    assert_eq!(after.len(), 2);
    assert_eq!(after[0], alice("a"));
    assert_eq!(after[1].name, "shop.example.com");
    assert_eq!(after[1].password.as_deref(), Some(NEW));
}

/// A run in which something happens while the confirm is open.
fn save_while(url: &str, change: impl Fn(&SimBrowser)) -> SaveOutcome {
    let b = browser(url);
    let v = SaveVault::new([]);
    let ui = SimSaveUi::typing(&b, "alice", NEW).while_open(|window| {
        if window == Window::Confirm {
            change(&b)
        }
    });
    save(&b, &v, &ui)
}

#[test]
fn save_055_the_page_changed() {
    let changed = "The page changed";
    for (from, to) in [
        (SHOP, "https://evil.example/join"),
        (SHOP, "https://www.example.com/join"),
        (SHOP, "https://shop.example.com:8443/join"),
        ("http://localhost/join", "https://localhost/join"),
    ] {
        let out = save_while(from, |b| b.navigate(signup(to)));
        assert_refused(&out, changed);
    }
    // Another page of the same site is fine.
    let out = save_while(SHOP, |b| {
        b.navigate(signup("https://shop.example.com/welcome"))
    });
    assert_saved(&out);

    // Only one source confirms it now.
    let out = save_while(SHOP, |b| b.with(|s| s.script = ScriptMode::Unavailable));
    assert_refused(&out, changed);
    let out = save_while(SHOP, |b| b.with(|s| s.ax_url_available = false));
    assert_refused(&out, changed);

    // Nothing says where it is.
    let out = save_while(SHOP, |b| {
        b.with(|s| {
            s.ax_url_available = false;
            s.script = ScriptMode::Unavailable;
        })
    });
    assert_refused(&out, "Couldn't read the page address");

    // Another app, or the same browser started again.
    let out = save_while(SHOP, |b| b.with(|s| s.app = Some(other_app("Notes"))));
    assert_refused(&out, "Notes");
    let out = save_while(SHOP, |b| b.with(|s| s.app.as_mut().unwrap().pid += 1));
    assert_refused(&out, changed);
}

#[test]
fn save_056_the_vault_changed() {
    type Elsewhere = fn(&mut Vec<Stored>);
    let run_with = |entries: Vec<Stored>, change: Elsewhere| {
        let b = browser(SHOP);
        let v = SaveVault::new(entries);
        let ui = SimSaveUi::typing(&b, "alice", NEW).while_open(|window| {
            if window == Window::Confirm {
                v.elsewhere(change)
            }
        });
        save(&b, &v, &ui)
    };
    let full = || Stored::full("a", ORIGIN, "alice", OLD);
    let changes: [Elsewhere; 13] = [
        |all| all[0].password = Some("wfsecret-elsewhere".into()),
        // Even to the one that would be written.
        |all| all[0].password = Some(NEW.into()),
        |all| all[0].name.push('!'),
        |all| all[0].username = Some("Alice".into()),
        |all| all[0].folder = None,
        |all| all[0].totp = None,
        |all| all[0].uris[1].1 = None,
        |all| all[0].notes = None,
        |all| all[0].fields.clear(),
        |all| all[0].history.clear(),
        |all| all[0].block = Some(EditBlock::OwnKey),
        |all| all.clear(),
        |all| all.push(alice("b")),
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let out = run_with(vec![full()], change);
        assert_refused(&out, "The vault changed");
        assert!(matches!(out, SaveOutcome::Refused(_)), "change {i}");
    }
    // The login was added elsewhere before it was saved here.
    let out = run_with(vec![], |all| all.push(alice("b")));
    assert_refused(&out, "The vault changed");

    // What has nothing to do with it doesn't matter, nor does the order.
    let bob = || Stored::new("b", ORIGIN, Some("bob"), OLD);
    let out = run_with(vec![full(), bob()], |all| {
        all[1].password = Some("wfsecret-elsewhere".into());
        all.reverse();
    });
    assert_updated(&out);
}

// ---------- entries that aren't edited ----------

/// The entry stays as it is, and a new login goes beside it.
#[track_caller]
fn assert_left_alone(entry: Stored, why: &str) {
    let b = browser(SHOP);
    let v = SaveVault::new([entry.clone()]);
    let ui = SimSaveUi::typing(&b, "alice", NEW);
    assert_saved(&save(&b, &v, &ui));
    let confirm = ui.last_confirm();
    assert!(matches!(confirm.kind, SaveKind::NotEditable { .. }));
    let says = confirm.warnings().join(" ");
    assert!(says.contains(why), "{says}");
    assert!(says.contains("\"Entry a\" stays as it is"), "{says}");
    let after = v.server();
    assert_eq!(after.len(), 2);
    assert_eq!(after[0], entry);
    assert_eq!(after[1].name, "shop.example.com (new password)");
    if entry.block == Some(EditBlock::AsksPassword) {
        assert_eq!(v.reads(), ["new-2"]);
    }
}

#[test]
fn save_070_an_entry_with_its_own_key_gets_a_login_beside_it() {
    assert_left_alone(alice("a").blocked(EditBlock::OwnKey), "own encryption key");
}

#[test]
fn save_071_an_entry_that_asks_for_the_master_password_is_not_read() {
    let entry = alice("a").blocked(EditBlock::AsksPassword);
    assert_left_alone(entry, "asks for the master password");
}

#[test]
fn save_072_an_entry_of_an_organization_gets_a_login_beside_it() {
    assert_left_alone(alice("a").blocked(EditBlock::Organization), "organization");
}

#[test]
fn save_073_notes_that_would_not_survive() {
    for notes in [
        "# recovery codes",
        "codes:\n# 1234",
        "\nblank first",
        "blank last\n",
    ] {
        assert_left_alone(alice("a").with_notes(notes), "change its notes");
    }
}

#[test]
fn save_074_only_the_password_changes() {
    let full = || Stored::full("a", ORIGIN, "alice", OLD);
    for entry in [
        full(),
        Stored {
            password: None,
            ..full()
        },
    ] {
        let b = browser(SHOP);
        let v = SaveVault::new([entry.clone()]);
        let ui = SimSaveUi::typing(&b, "alice", NEW);
        assert_updated(&save(&b, &v, &ui));
        let mut expected = Stored {
            password: Some(NEW.into()),
            ..entry.clone()
        };
        if entry.password.is_some() {
            let first = ("2026-12-28".into(), OLD.into());
            expected.history.insert(0, first);
        }
        assert_eq!(v.server(), [expected]);
    }
}

#[test]
fn save_075_without_proof_nothing_is_edited() {
    let entry = alice("a").blocked(EditBlock::Unknown);
    assert_left_alone(entry, "wardenfill can't tell");
}

#[test]
fn save_077_an_entry_that_cannot_be_read_is_not_edited() {
    let entry = Stored {
        unreadable: true,
        ..alice("a")
    };
    assert_left_alone(entry, "couldn't read all of it");
}

#[test]
fn save_078_a_client_that_cannot_update_safely() {
    assert_left_alone(alice("a").blocked(EditBlock::Client), "This vault client");
}

// ---------- saying what happened ----------

/// A run with this vault, and its notice.
fn save_in(v: &SaveVault) -> (SaveOutcome, String) {
    let b = browser(SHOP);
    let ui = SimSaveUi::typing(&b, "alice", NEW);
    let out = save(&b, v, &ui);
    let notice = b.with(|s| s.notices.concat());
    (out, notice)
}

#[test]
fn save_080_read_back_as_expected() {
    // Also if the client's file is only half written at first.
    for reads in [0, 2] {
        let v = SaveVault::new([]).half_written_for(reads);
        let (out, notice) = save_in(&v);
        assert_saved(&out);
        assert_eq!(notice, "Saved a new login for shop.example.com.");

        let v = SaveVault::new([alice("a")]).half_written_for(reads);
        let (out, notice) = save_in(&v);
        assert_updated(&out);
        assert_eq!(notice, "Updated the password of \"Entry a\".");
    }
}

#[test]
fn save_081_an_error_after_the_server_saved() {
    let v = SaveVault::new([]).on_write(OnWrite::FailsAfter);
    let (out, notice) = save_in(&v);
    assert_saved(&out);
    assert!(notice.starts_with("Saved"));
    assert_eq!(v.server().len(), 1);

    let v = SaveVault::new([alice("a")]).on_write(OnWrite::FailsAfter);
    let (out, _) = save_in(&v);
    assert_updated(&out);
    assert_eq!(v.server()[0].history.len(), 1);
}

#[test]
fn save_082_an_error_before_the_server_saved() {
    for entries in [vec![], vec![alice("a")]] {
        let v = SaveVault::new(entries.clone()).on_write(OnWrite::FailsBefore);
        let (out, notice) = save_in(&v);
        assert_eq!(out, SaveOutcome::NotSaved);
        assert!(notice.ends_with("Nothing was saved."));
        assert_eq!(v.server(), entries);
    }
}

#[test]
fn save_083_nobody_can_tell() {
    for entries in [vec![], vec![alice("a")]] {
        for what in [
            OnWrite::LosesServer { saved: true },
            OnWrite::LosesServer { saved: false },
            OnWrite::ThenLocks,
        ] {
            let v = SaveVault::new(entries.clone()).on_write(what);
            let (out, notice) = save_in(&v);
            assert!(matches!(out, SaveOutcome::Uncertain { .. }), "{out:?}");
            assert!(notice.contains("may have been saved. Check the vault."));
            // The look never starts an unlock.
            assert_eq!(v.unlocks(), 0);
        }
        // The client's file stays broken.
        let v = SaveVault::new(entries).half_written_for(100);
        let (out, _) = save_in(&v);
        assert!(matches!(out, SaveOutcome::Uncertain { .. }), "{out:?}");
    }
    // The client says yes, but the new login isn't there.
    let v = SaveVault::new([]).on_write(OnWrite::SavesNothing);
    let (out, _) = save_in(&v);
    assert_eq!(out, SaveOutcome::Uncertain { entry: None });
}

#[test]
fn save_084_an_entry_that_reads_back_differently() {
    let changes: [fn(&mut Stored); 12] = [
        |e| e.name.push('!'),
        |e| e.folder = None,
        |e| e.username = None,
        |e| e.password = Some("wfsecret-ne".into()),
        |e| e.totp = None,
        |e| e.uris[0].1 = None,
        |e| e.uris.truncate(1),
        |e| e.notes = None,
        |e| e.fields.clear(),
        |e| e.history.clear(),
        |e| e.history.truncate(1),
        |e| e.block = Some(EditBlock::AsksPassword),
    ];
    for change in changes {
        for what in [OnWrite::Works, OnWrite::FailsAfter] {
            let full = Stored::full("a", ORIGIN, "alice", OLD);
            let v = SaveVault::new([full]).mangling(change).on_write(what);
            let (out, notice) = save_in(&v);
            assert!(matches!(out, SaveOutcome::CheckEntry { .. }), "{out:?}");
            assert!(notice.starts_with("Check \"Entry a\" in the web vault."));
        }
    }
    // Other dates in the history are no difference.
    let full = Stored::full("a", ORIGIN, "alice", OLD);
    let v = SaveVault::new([full]).mangling(|e| e.history[1].0 = "2026-01-02T00:00Z".into());
    assert_updated(&save_in(&v).0);
    // The client says yes, but nothing changed.
    let v = SaveVault::new([alice("a")]).on_write(OnWrite::SavesNothing);
    assert!(matches!(save_in(&v).0, SaveOutcome::CheckEntry { .. }));

    // A new login has no entry to name.
    let changes: [fn(&mut Stored); 4] = [
        |e| e.password = Some("wfsecret-ne".into()),
        |e| e.username = None,
        |e| e.uris[0].0 = "https://example.com".into(),
        |e| e.block = Some(EditBlock::AsksPassword),
    ];
    for change in changes {
        let v = SaveVault::new([]).mangling(change);
        let (out, _) = save_in(&v);
        assert_eq!(out, SaveOutcome::Uncertain { entry: None });
    }
}

#[test]
fn save_085_a_write_is_never_repeated() {
    for what in [
        OnWrite::FailsBefore,
        OnWrite::FailsAfter,
        OnWrite::LosesServer { saved: true },
        OnWrite::LosesServer { saved: false },
        OnWrite::ThenLocks,
        OnWrite::SavesNothing,
    ] {
        let v = SaveVault::new([]).on_write(what);
        save_in(&v);
        assert_eq!(
            v.writes(),
            [Write::Add {
                name: "shop.example.com".into(),
                username: Some("alice".into()),
                password: NEW.into(),
                origin: ORIGIN.into(),
            }],
            "{what:?}"
        );
        let v = SaveVault::new([alice("a").with_notes("wfnote")]).on_write(what);
        save_in(&v);
        assert_eq!(
            v.writes(),
            [Write::SetPassword {
                id: "a".into(),
                password: NEW.into(),
                notes: Some("wfnote".into()),
            }],
            "{what:?}"
        );
    }
}

// ---------- typing a generated password ----------

/// A run with a generated password: what became of it, and the password.
fn generate(b: &SimBrowser, v: &SaveVault) -> (PageFill, String) {
    let out = save(b, v, &SimSaveUi::generating(b, "alice"));
    let password = v.server()[0].password.clone().unwrap();
    assert_eq!(password.chars().count(), 20);
    (page_fill(&out), password)
}

fn notice(b: &SimBrowser) -> String {
    b.with(|s| s.notices.concat())
}

fn for_current_password() -> FieldHints {
    FieldHints {
        autocomplete: Some("current-password".into()),
        ..Default::default()
    }
}

/// A sign-up page with something else after the password field.
fn with_next(next: SimField) -> SimBrowser {
    let fields = vec![SimField::password("password"), next];
    SimBrowser::new(SimPage::new(SHOP, fields, 0))
}

#[test]
fn save_090_both_fields_of_a_sign_up_form() {
    for (entries, says) in [
        (vec![], "Saved a new login for shop.example.com."),
        (vec![alice("a")], "Updated the password of \"Entry a\"."),
    ] {
        // The focus can take a moment to get to the next field.
        for tab_takes in [0, 60, 450] {
            let b = browser(SHOP);
            b.with(|s| s.tab_takes = Duration::from_millis(tab_takes));
            let v = Rc::new(SaveVault::new(entries.clone()));
            // The vault has it before the first character is typed.
            let had = Rc::new(Cell::new(false));
            let (vault, seen) = (v.clone(), had.clone());
            b.after_chars(1, move |_| {
                let now = vault.server()[0].password.clone();
                seen.set(now.is_some_and(|p| p != OLD));
            });
            let (filled, password) = generate(&b, &v);
            assert_eq!(filled, PageFill::Both);
            assert!(had.get());
            assert_eq!(b.value("password"), password);
            assert_eq!(b.value("repeat"), password);
            assert_eq!(b.value("username"), "");
            assert_eq!(notice(&b), says);
        }
    }
}

#[test]
fn save_090_a_change_password_page() {
    let page = SimPage::new(
        SHOP,
        vec![
            SimField::password("current")
                .with_hints(for_current_password())
                .with_value(OLD),
            SimField::password("new"),
            SimField::password("repeat"),
        ],
        1,
    );
    let b = SimBrowser::new(page);
    let (filled, password) = generate(&b, &SaveVault::new([alice("a")]));
    assert_eq!(filled, PageFill::Both);
    assert_eq!(b.value("current"), OLD);
    assert_eq!(b.value("new"), password);
    assert_eq!(b.value("repeat"), password);
}

/// Only the first field was filled, and the notice says so.
#[track_caller]
fn assert_first_only(b: &SimBrowser, next: &str) {
    let (filled, password) = generate(b, &SaveVault::new([]));
    assert_eq!(filled, PageFill::FirstOnly);
    assert_eq!(b.value("password"), password);
    assert_eq!(b.typed_total(), password);
    assert_eq!(b.value("next"), next);
    let notice = notice(b);
    assert!(notice.starts_with("Saved a new login for shop.example.com. "));
    assert!(
        notice.contains("A field to repeat the password wasn't filled."),
        "{notice}"
    );
}

#[test]
fn save_091_a_next_field_that_is_not_to_repeat_the_password() {
    let next = || SimField::password("next");
    for field in [
        SimField::text("next"),
        SimField::button("next"),
        SimField::select("next"),
        next().with_hints(for_current_password()),
        next().with_hints(FieldHints {
            labels: vec!["Old password".into()],
            ..Default::default()
        }),
        next().framed("https://id.example.net/form"),
        next().framed("https://shop.example.com:8443/form"),
        next().unreadable(),
    ] {
        assert_first_only(&with_next(field), "");
    }
    assert_first_only(
        &with_next(next().with_value("wfsecret-there")),
        "wfsecret-there",
    );
}

#[test]
fn save_091_a_next_field_that_the_browser_does_not_tell_enough_about() {
    let next = || with_next(SimField::password("next"));
    // Whether it is empty.
    let b = next();
    b.with(|s| s.content_available = false);
    assert_first_only(&b, "");
    // Where it is.
    let b = next();
    b.after_chars(20, |s| s.ax_url_available = false);
    assert_first_only(&b, "");
    // It is in another tab.
    let b = next();
    b.after_chars(20, |s| s.tab_token += 1);
    assert_first_only(&b, "");
    // The focus doesn't get there in time.
    let b = next();
    b.with(|s| s.tab_takes = Duration::from_millis(700));
    assert_first_only(&b, "");
}

#[test]
fn save_091_no_next_field() {
    for to_address_bar in [false, true] {
        let mut page = SimPage::new(SHOP, vec![SimField::password("password")], 0);
        page.tab_leaves_page = to_address_bar;
        let b = SimBrowser::new(page);
        let (filled, password) = generate(&b, &SaveVault::new([]));
        assert_eq!(filled, PageFill::FirstOnly);
        assert_eq!(b.typed_total(), password);
    }
}

#[track_caller]
fn assert_stopped(b: &SimBrowser, filled: PageFill) {
    assert_eq!(filled, PageFill::Stopped);
    let notice = notice(b);
    assert!(
        notice.starts_with("Saved a new login for shop.example.com, but filling stopped."),
        "{notice}"
    );
    assert!(notice.contains("press the hotkey"));
}

#[test]
fn save_092_a_script_moves_the_focus_while_the_password_is_typed() {
    // After so many characters: what the two fields have in the end.
    for (after, first, second) in [
        (1, 8, 0),
        (8, 8, 0),
        (9, 16, 0),
        (17, 20, 0),
        (21, 20, 8),
        (40, 20, 20),
    ] {
        let b = browser(SHOP);
        b.with(|s| s.steal_focus_after = Some(after));
        let (filled, password) = generate(&b, &SaveVault::new([]));
        assert_stopped(&b, filled);
        assert_eq!(b.value("password"), password[..first], "{after}");
        assert_eq!(b.value("repeat"), password[..second], "{after}");
        assert_eq!(b.value("search"), "");
    }
}

#[test]
fn save_092_anything_else_that_changes_while_typing() {
    let b = browser(SHOP);
    b.with(|s| s.switch_app_after = Some(8));
    let (filled, _) = generate(&b, &SaveVault::new([]));
    assert_stopped(&b, filled);
    assert_eq!(b.typed_into("com.example.messages"), "");

    let b = browser(SHOP);
    b.after_chars(8, |s| s.page.url = "https://evil.example/".into());
    let (filled, _) = generate(&b, &SaveVault::new([]));
    assert_stopped(&b, filled);
    assert_eq!(b.typed_total().len(), 8);
}

#[test]
fn save_092_the_focus_moved_before_the_typing() {
    // The page has another field in focus, or the same site's next page.
    let moves: [fn(&SimBrowser); 2] = [
        |b| b.with(|s| s.page.focus = Some(2)),
        |b| b.navigate(signup(SHOP)),
    ];
    for change in moves {
        let b = browser(SHOP);
        let v = SaveVault::new([]);
        let ui = SimSaveUi::generating(&b, "alice").while_open(|window| {
            if window == Window::Confirm {
                change(&b)
            }
        });
        let out = save(&b, &v, &ui);
        assert_stopped(&b, page_fill(&out));
        assert_eq!(b.typed_total(), "");
    }
}

/// Lock, sleep and so on, after so many characters were typed.
#[test]
fn save_092_nothing_more_is_typed_after_a_lock() {
    // At the write, before anything is typed.
    let b = browser(SHOP);
    let interrupted = Rc::new(Cell::new(false));
    let lock = interrupted.clone();
    // Sync 1 is before the form, 2 before the write, and 3 after it.
    let v = SaveVault::new([])
        .on_write(OnWrite::FailsAfter)
        .on_sync(move |n| lock.set(n == 3));
    let mut ui = SimSaveUi::generating(&b, "alice");
    ui.interrupted = interrupted;
    let out = save(&b, &v, &ui);
    assert_stopped(&b, page_fill(&out));
    assert_eq!(b.typed_total(), "");

    // Between the two fields.
    let b = browser(SHOP);
    let mut ui = SimSaveUi::generating(&b, "alice");
    ui.interrupted = Rc::new(Cell::new(false));
    let lock = ui.interrupted.clone();
    b.after_chars(20, move |_| lock.set(true));
    let out = save(&b, &SaveVault::new([]), &ui);
    assert_eq!(page_fill(&out), PageFill::FirstOnly);
    assert_eq!(b.value("repeat"), "");
}

#[test]
fn save_092_the_hotkey_fills_it_after_a_stop() {
    let b = browser(SHOP);
    b.with(|s| s.steal_focus_after = Some(1));
    let v = SaveVault::new([]);
    let mut e = test_engine();
    let ui = SimSaveUi::generating(&b, "alice");
    let out = run(&mut e, &b, &v, &ui, &SimPicker::escape());
    assert_stopped(&b, page_fill(&out));

    // As the notice says.
    b.with(|s| {
        s.page.focus = Some(1);
        s.page.fields[1].value.clear();
    });
    let out = e.on_hotkey(&b, &v, &SimPicker::preselected());
    assert!(matches!(out, FillOutcome::Filled { .. }), "{out:?}");
    assert_eq!(Some(b.value("password")), v.server()[0].password);
}

#[test]
fn save_093_no_return_on_an_auto_submit_site() {
    let b = browser(SHOP);
    let v = SaveVault::new([]);
    let mut e = test_engine();
    e.settings.auto_submit_sites = vec!["example.com".into()];
    let ui = SimSaveUi::generating(&b, "alice");
    let out = run(&mut e, &b, &v, &ui, &SimPicker::escape());
    assert_eq!(page_fill(&out), PageFill::Both);
    assert_eq!(b.with(|s| (s.returns, s.submissions.len())), (0, 0));

    // The setting does work for this site.
    b.navigate(signup(SHOP));
    e.on_hotkey(&b, &v, &SimPicker::preselected());
    assert_eq!(b.with(|s| s.returns), 1);
}

#[test]
fn save_094_a_field_that_shows_its_text() {
    let page = SimPage::new(
        SHOP,
        vec![SimField::text("password"), SimField::password("repeat")],
        0,
    );
    let b = SimBrowser::new(page);
    let ui = SimSaveUi::generating(&b, "alice");
    let out = save(&b, &SaveVault::new([]), &ui);
    assert_saved(&out);
    assert_eq!(page_fill(&out), PageFill::NotMeant);
    assert_eq!(b.typed_total(), "");
    assert_eq!(
        ui.requests.borrow()[0].generate,
        Generate::Allowed { will_fill: false }
    );

    // It shows its text only since the window opened.
    let b = browser(SHOP);
    let ui = SimSaveUi::generating(&b, "alice")
        .while_open(|_| b.with(|s| s.page.fields[1].kind = FieldKind::Text));
    let out = save(&b, &SaveVault::new([]), &ui);
    assert_stopped(&b, page_fill(&out));
    assert_eq!(b.typed_total(), "");
}

#[test]
fn save_095_a_field_for_the_current_password() {
    let page = || {
        let current = SimField::password("current").with_hints(for_current_password());
        SimBrowser::new(SimPage::new(
            SHOP,
            vec![current, SimField::password("new")],
            0,
        ))
    };
    // Return does nothing in the form then, so its time runs out.
    let b = page();
    let v = SaveVault::new([alice("a")]);
    let ui = SimSaveUi::generating(&b, "alice");
    assert_refused(&save(&b, &v, &ui), "5 minutes");
    let request = ui.requests.borrow()[0].clone();
    assert_eq!(request.generate, Generate::Refused(CURRENT_PASSWORD_HINT));
    assert_eq!(request.way, PasswordWay::Type);
    assert_eq!(v.writes(), []);

    // Typing works, for a normal sign-in page marks its field like this.
    let b = page();
    let ui = SimSaveUi::typing(&b, "alice", NEW).keeping_way();
    assert_updated(&save(&b, &v, &ui));
    assert_eq!(v.server()[0].password.as_deref(), Some(NEW));
}

#[test]
fn save_096_a_typed_password_is_not_typed_into_the_page() {
    for entries in [vec![], vec![alice("a")]] {
        let b = browser(SHOP);
        let v = SaveVault::new(entries);
        let out = save(&b, &v, &SimSaveUi::typing(&b, "alice", NEW));
        assert_eq!(page_fill(&out), PageFill::NotMeant);
        assert_eq!(v.server()[0].password.as_deref(), Some(NEW));
        assert_eq!(b.value("password"), "");
        assert_eq!(b.value("repeat"), "");
    }
}

#[test]
fn save_097_nothing_is_typed_unless_the_login_is_saved() {
    let nothing_typed = |v: SaveVault| {
        let b = browser(SHOP);
        let out = save(&b, &v, &SimSaveUi::generating(&b, "alice"));
        let saved = matches!(out, SaveOutcome::Saved { .. } | SaveOutcome::Updated { .. });
        assert!(!saved, "{out:?}");
        assert_eq!(v.writes().len(), 1);
        assert_eq!(b.typed_total(), "");
        assert_eq!(b.with(|s| s.tabs), 0);
    };
    for entries in [vec![], vec![alice("a")]] {
        for what in [
            OnWrite::FailsBefore,
            OnWrite::LosesServer { saved: true },
            OnWrite::LosesServer { saved: false },
            OnWrite::ThenLocks,
            OnWrite::SavesNothing,
        ] {
            nothing_typed(SaveVault::new(entries.clone()).on_write(what));
        }
        nothing_typed(SaveVault::new(entries.clone()).half_written_for(100));
        // It was saved, but not like this.
        nothing_typed(SaveVault::new(entries).mangling(|e| e.password = Some("wfsecret-x".into())));
    }
}

#[test]
fn save_098_the_new_login_is_in_the_picker_right_away() {
    let b = browser(SHOP);
    let v = SaveVault::new([alice("a")]);
    let mut e = test_engine();
    let ui = SimSaveUi::generating(&b, "carol");
    let out = run(&mut e, &b, &v, &ui, &SimPicker::escape());
    let SaveOutcome::Saved { id, .. } = out else {
        panic!("{out:?}");
    };
    // Without another sync.
    v.set_offline(true);
    b.navigate(SimPage::login("https://shop.example.com/login", 1));
    let picker = SimPicker::pick_id(&id);
    e.on_hotkey(&b, &v, &picker);
    let request = picker.last_request();
    let item = request.items.iter().find(|i| i.id == id).unwrap();
    assert_eq!(item.username.as_deref(), Some("carol"));
    assert!(item.matched);
    assert_eq!(Some(b.value("password")), v.server()[1].password);
}
