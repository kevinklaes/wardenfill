//! Terminal commands for trying things on a Mac before the menu bar app.

use std::time::{Duration, Instant};

use objc2_app_kit::NSApplication;
use wardenfill_core::card::{recognise, CardPart, FieldHints};
use wardenfill_core::context::{self, target_for, Target};
use wardenfill_core::engine::Engine;
use wardenfill_core::platform::{FieldContent, FocusedElement, Picker, Platform, ScriptUrl};
use wardenfill_core::save::SaveUi;
use wardenfill_core::settings::Settings;
use wardenfill_macos::panel::PanelPicker;
use wardenfill_macos::picker::OsaPicker;
use wardenfill_macos::save_panel::PanelSaveUi;
use wardenfill_macos::{ax, keys, script, MacPlatform};

use super::app;
use crate::config;
use crate::save_parts::{Interrupts, TestSaveUi};

fn countdown(secs: u64, what: &str) {
    eprintln!("Click into {what} in the browser within {secs} s...");
    for i in (1..=secs).rev() {
        eprint!("{i} ");
        std::thread::sleep(Duration::from_secs(1));
    }
    eprintln!();
}

fn ensure_trusted() -> bool {
    if ax::trusted() {
        return true;
    }
    ax::prompt_for_trust();
    eprintln!(
        "This terminal (or wardenfill) needs Accessibility permission: {}. Turn it on, then run the command again.",
        wardenfill_macos::permission_setting()
    );
    false
}

/// `wardenfill probe`: prints what the helper can see, without the vault.
/// Answers spike 0.1 (does Orion expose AXURL on its web areas, including
/// iframes?) and 0.3 (is a password field reported as AXSecureTextField?).
pub fn probe(delay: u64) -> i32 {
    if !ensure_trusted() {
        return 1;
    }
    countdown(delay, "a login or card field");
    let p = MacPlatform::default();
    let app = p.frontmost_app();
    println!(
        "Frontmost app: {:?}",
        app.as_ref().map(|a| (&a.name, &a.bundle_id, a.pid))
    );
    let settings = config::load_settings();
    let target = app
        .as_ref()
        .and_then(|a| target_for(&a.bundle_id, &settings));
    let browser = match &target {
        Some(Target::Browser(b)) => Some(*b),
        _ => None,
    };
    println!(
        "Supported: {}",
        match &target {
            Some(Target::Browser(b)) => format!("yes, browser {}", b.name),
            Some(Target::App(a)) =>
                format!("yes, app {} (matched by macapp://<bundle id>)", a.name),
            None => "no (add it under extra_apps in settings)".into(),
        }
    );
    if let Some(a) = &app {
        println!("Signed by: {}", p.app_signer(a).describe());
    }

    let mut field = None;
    match ax::focused_field_report(app.as_ref().map(|a| a.pid)) {
        Err(errs) => {
            println!("Accessibility: no focused element could be read");
            for (how, code) in errs {
                println!("  asked {how}: AX error {code} ({})", ax::error_name(code));
            }
        }
        Ok(ax::FieldReport {
            report: r,
            hints,
            content,
        }) => {
            println!("Focused element:");
            println!(
                "  role: {:?}  subrole: {:?}  pid: {:?}",
                r.role, r.subrole, r.pid
            );
            println!(
                "  field kind: {:?}  looks like a one-time-code field: {}",
                r.focus.kind, r.focus.looks_like_otp
            );
            println!(
                "  inside page content (AXWebArea found): {}",
                r.focus.in_web_content
            );
            println!("  web areas, innermost first:");
            if r.web_area_urls.is_empty() {
                println!("    (none)");
            }
            for (i, u) in r.web_area_urls.iter().enumerate() {
                println!(
                    "    {i}: AXURL = {}",
                    u.as_deref().unwrap_or("(not exposed)")
                );
            }
            println!("  ancestry: {}", r.ancestry.join(" > "));
            println!(
                "  element token: {:x}  window token: {:x}  page token: {}",
                r.focus.token,
                r.focus.window_token,
                r.focus
                    .page_token
                    .map_or("none".into(), |t| format!("{t:x}"))
            );
            println!(
                "  every element up to the window could be read: {}",
                r.focus.reached_window
            );
            print_hints(&r.focus, &hints, content);
            field = Some(r.focus);
        }
    }
    if let (Some(a), Some(b)) = (&app, browser) {
        let t = Instant::now();
        match script::tab_url(b, &a.bundle_id) {
            ScriptUrl::Url(u) => {
                println!("AppleScript tab URL: {u} ({} ms)", t.elapsed().as_millis())
            }
            ScriptUrl::PermissionDenied => {
                println!("AppleScript: Automation permission for {} is off", b.name)
            }
            ScriptUrl::Unavailable(e) => println!("AppleScript: no URL ({e})"),
        }
    }
    let decision = context::resolve(
        p.frontmost_app(),
        p.focused_element(),
        |b| p.script_tab_url(b),
        &settings,
    );
    match decision {
        Ok(c) => println!(
            "Decision: would fill for {} ({}; single source: {}, not encrypted: {})",
            c.display_name(),
            c.url.as_str(),
            c.single_source,
            c.not_encrypted
        ),
        Err(r) => println!("Decision: would not fill: {}", r.message()),
    }
    print_card_decision(&p, field, &settings);
    0
}

/// What the page says about the field, and the card part that follows from
/// it. Of the content only whether there is any.
fn print_hints(focus: &FocusedElement, hints: &FieldHints, content: FieldContent) {
    println!("  hints:");
    println!("    labels: {:?}", hints.labels);
    println!("    placeholder: {:?}", hints.placeholder);
    println!("    DOM identifier: {:?}", hints.dom_id);
    println!("    help: {:?}", hints.help);
    println!("    autocomplete: {:?}", hints.autocomplete);
    println!("    groups around it: {:?}", hints.groups);
    println!("  dropdown: {}  content: {content:?}", focus.dropdown);
    println!(
        "  recognised as a card field: {:?}",
        recognise(focus.kind, focus.dropdown, hints)
    );
}

/// Whether a card could go into this field, whatever it is recognised as.
fn print_card_decision(p: &MacPlatform, field: Option<FocusedElement>, settings: &Settings) {
    match context::resolve_card(p.frontmost_app(), field, |b| p.script_tab_url(b), settings) {
        Ok(c) => {
            let (tab, frame) = (c.place.tab.host(), c.place.frame.host());
            println!(
                "Card decision: a card could be filled; tab {tab}, frame {frame} (asks before this frame: {}; single source: {})",
                tab != frame,
                c.single_source
            );
        }
        Err(r) => println!("Card decision: would not fill a card: {}", r.message()),
    }
}

/// `wardenfill type-test`: spike 0.2, typing speed and acceptance.
pub fn type_test(delay: u64, text: Option<String>) -> i32 {
    if !ensure_trusted() {
        return 1;
    }
    let text = text.unwrap_or_else(|| "Typing-test yz@ü 1234 äöß €".to_string());
    countdown(delay, "a text or password field");
    let t = Instant::now();
    keys::wait_for_modifiers_released(Duration::from_secs(2));
    keys::type_text(&text, Duration::from_millis(3));
    let secs = t.elapsed().as_secs_f64();
    println!(
        "Typed {} characters in {:.0} ms ({:.0} characters per second). Compare what arrived with: {text}",
        text.chars().count(),
        secs * 1000.0,
        text.chars().count() as f64 / secs
    );
    0
}

/// `wardenfill fill`: one full fill from the terminal. With `card`, the same
/// as "Fill a card field" in the menu.
pub fn fill(delay: u64, card: Option<CardPart>) -> i32 {
    if !ensure_trusted() {
        return 1;
    }
    let settings = config::load_settings();
    let vault = config::vault(&settings);
    let mut engine = Engine::new(settings);
    engine.set_recent(config::load_recent());
    engine.set_pins(config::load_pins());
    countdown(
        delay,
        match card {
            Some(_) => "the card field",
            None => "the login field",
        },
    );
    // The Mac checks drive the real picker panel with real key presses.
    if let Ok(script) = std::env::var("WARDENFILL_TEST_KEYS") {
        match wardenfill_core::picker_model::parse_key_script(&script) {
            Ok(keys) => press_when_panel_opens(keys),
            Err(e) => {
                eprintln!("WARDENFILL_TEST_KEYS: {e}");
                return 2;
            }
        }
    }
    // The Mac test runner picks by item name instead of showing the dialog.
    let picker: Box<dyn Picker> = match std::env::var("WARDENFILL_TEST_PICK") {
        Ok(name) => Box::new(NamePicker(name)),
        Err(_) if engine.settings.picker == "dialog" => Box::new(OsaPicker),
        Err(_) => Box::new(PanelPicker),
    };
    let platform = MacPlatform::default();
    let out = match card {
        Some(part) => engine.on_card_field(part, &platform, &vault, &*picker),
        None => engine.on_hotkey(&platform, &vault, &*picker),
    };
    config::save_recent(engine.recent());
    if engine.take_pins_changed() {
        config::save_pins(engine.pins());
    }
    println!("{out:?}");
    eprintln!("Waiting for any copied code to be cleared from the clipboard...");
    if wardenfill_macos::pasteboard::wait_for_pending_clears() {
        eprintln!("Cleared the clipboard.");
    }
    0
}

/// `wardenfill save`: the same as "Save a login..." in the menu.
pub fn save(delay: u64) -> i32 {
    if !ensure_trusted() {
        return 1;
    }
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return 2;
    };
    let ns_app = start_app(mtm);
    let interrupts = Interrupts::default();
    let interrupted = interrupts.since(interrupts.count());
    let _observers = app::observe_sleep_and_lock(&interrupts, || {});
    // As in the menu bar app, the run has a thread of its own. This one hears
    // of a lock all the time that way, also while no window is open.
    let run = std::thread::spawn(move || save_run(delay, interrupted));
    while !run.is_finished() {
        pump(&ns_app, 0.1);
    }
    run.join().unwrap_or(1)
}

fn save_run(delay: u64, interrupted: impl Fn() -> bool + Send + Sync + 'static) -> i32 {
    let settings = config::load_settings();
    let vault = config::vault(&settings);
    let mut engine = Engine::new(settings);
    engine.set_recent(config::load_recent());
    engine.set_pins(config::load_pins());
    countdown(delay, "the page, or its field for the new password,");
    // The Mac checks answer without the window, on test hosts only.
    let (picker, ui): (Box<dyn Picker>, Box<dyn SaveUi>) =
        match std::env::var("WARDENFILL_TEST_SAVE") {
            Ok(username) => (
                // Picks nothing and answers no.
                Box::new(NamePicker(String::new())),
                Box::new(TestSaveUi::new(username, interrupted)),
            ),
            Err(_) => (
                app::picker(&engine.settings),
                Box::new(PanelSaveUi::new(interrupted)),
            ),
        };
    let out = engine.on_save(&MacPlatform::default(), &vault, &*picker, &*ui);
    if engine.take_pins_changed() {
        config::save_pins(engine.pins());
    }
    println!("{out:?}");
    if let Some(message) = out.message() {
        eprintln!("{message}");
    }
    0
}

/// `wardenfill allow <bundle id>`: allow filling into an installed app now,
/// instead of answering the question on its first fill (NATIVE-020). The
/// Mac test runner uses it, and it lets people check an app's signer.
pub fn allow(bundle_id: &str) -> i32 {
    use wardenfill_core::apps::target_for;
    let settings = config::load_settings();
    let Some(target) = target_for(bundle_id, &settings) else {
        eprintln!("{bundle_id} isn't a supported browser or app. Add it under extra_apps in settings first.");
        return 1;
    };
    let Some(path) = wardenfill_macos::signer::app_path_for_bundle_id(bundle_id) else {
        eprintln!("No installed app has the bundle id {bundle_id}.");
        return 1;
    };
    let signer = wardenfill_macos::signer::signer_of_path(&path);
    let Some(pin) = signer.pin() else {
        eprintln!(
            "{} ({path}) isn't signed by an identified developer (signer: {}), so wardenfill won't fill into it.",
            target.name(),
            signer.describe()
        );
        return 1;
    };
    let mut pins = config::load_pins();
    pins.insert(bundle_id.to_ascii_lowercase(), pin);
    config::save_pins(&pins);
    println!(
        "Allowed {} ({path}), signed by {}.",
        target.name(),
        signer.describe()
    );
    0
}

/// Picks the row with this name and answers no to every confirm. Used only
/// by `wardenfill fill` and `wardenfill save` under the Mac test runner.
struct NamePicker(String);

impl Picker for NamePicker {
    fn pick(
        &self,
        r: &wardenfill_core::platform::PickerRequest,
    ) -> wardenfill_core::platform::PickerChoice {
        use wardenfill_core::platform::{PickerAction, PickerChoice};
        match r.items.iter().find(|i| i.name == self.0) {
            Some(i) => PickerChoice::Item {
                id: i.id.clone(),
                action: PickerAction::Fill,
            },
            None => PickerChoice::Cancelled,
        }
    }
    fn pick_card(&self, r: &wardenfill_core::platform::CardPickerRequest) -> Option<String> {
        r.cards
            .iter()
            .find(|c| c.name == self.0)
            .map(|c| c.id.clone())
    }
    fn confirm(&self, _message: &str) -> bool {
        false
    }
}

/// Permission part of `wardenfill doctor`.
pub fn doctor_permissions() -> bool {
    let mut ok = true;
    if ax::trusted() {
        println!("Accessibility: allowed");
    } else {
        ok = false;
        println!(
            "Accessibility: not allowed for this process. Turn it on in {}.",
            wardenfill_macos::permission_setting()
        );
    }
    let settings = config::load_settings();
    for b in context::BROWSERS
        .iter()
        .filter(|b| b.url_script.is_some())
        .filter(|b| {
            !b.bundle_ids.iter().any(|id| {
                settings
                    .disabled_apps
                    .iter()
                    .any(|d| d.eq_ignore_ascii_case(id))
            })
        })
    {
        let running = b.bundle_ids.iter().find(|id| {
            !objc2_app_kit::NSRunningApplication::runningApplicationsWithBundleIdentifier(
                &objc2_foundation::NSString::from_str(id),
            )
            .is_empty()
        });
        match running {
            None => {}
            Some(id) => match script::tab_url(b, id) {
                ScriptUrl::Url(_) => println!("{}: Automation allowed, tab URL readable", b.name),
                ScriptUrl::PermissionDenied => {
                    ok = false;
                    println!("{}: Automation is off. Turn it on in System Settings > Privacy & Security > Automation.", b.name)
                }
                ScriptUrl::Unavailable(e) => println!("{}: running, no tab URL ({e})", b.name),
            },
        }
    }
    ok
}

/// AppKit for a command that has windows or waits for events.
fn start_app(mtm: objc2::MainThreadMarker) -> objc2::rc::Retained<NSApplication> {
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(objc2_app_kit::NSApplicationActivationPolicy::Accessory);
    app.finishLaunching();
    app
}

/// Handles the events of the next `secs` seconds.
fn pump(app: &NSApplication, secs: f64) {
    let until = objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(secs);
    loop {
        if until.timeIntervalSinceNow() <= 0.0 {
            break;
        }
        let step = objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(0.05);
        if let Some(ev) = app.nextEventMatchingMask_untilDate_inMode_dequeue(
            objc2_app_kit::NSEventMask::Any,
            Some(&step),
            unsafe { objc2_foundation::NSDefaultRunLoopMode },
            true,
        ) {
            app.sendEvent(&ev);
        }
    }
}

/// `wardenfill hotkey-check OLD NEW`: registers OLD, switches to NEW the
/// way the settings window does, then presses each with synthesized key
/// events and reports which one reached wardenfill (APP-020). With
/// `--hold HOTKEY SECONDS` it only registers HOTKEY for that long, to play
/// another app holding it (APP-021).
pub fn hotkey_check(args: &[String]) -> i32 {
    use global_hotkey::hotkey::HotKey;
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
    use std::str::FromStr;
    use std::sync::{Arc, Mutex};
    use wardenfill_core::settings_form::{normalize_hotkey, switch_hotkey, HotkeyRegistry};

    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return 2;
    };
    let app = start_app(mtm);
    let pump = |secs: f64| pump(&app, secs);
    let manager = match GlobalHotKeyManager::new() {
        Ok(m) => m,
        Err(e) => {
            eprintln!("hotkey manager: {e}");
            return 1;
        }
    };

    if args.first().map(String::as_str) == Some("--hold") {
        let (Some(h), secs) = (args.get(1), args.get(2).and_then(|s| s.parse::<f64>().ok())) else {
            eprintln!("usage: wardenfill hotkey-check --hold HOTKEY SECONDS");
            return 2;
        };
        let hk = match normalize_hotkey(h)
            .ok()
            .and_then(|n| HotKey::from_str(&n).ok())
        {
            Some(k) => k,
            None => return 2,
        };
        match manager.register(hk) {
            Ok(()) => println!("holding {h}"),
            Err(e) => {
                println!("couldn't hold {h}: {e}");
                return 1;
            }
        }
        pump(secs.unwrap_or(20.0));
        return 0;
    }

    let (Some(old), Some(new)) = (args.first(), args.get(1)) else {
        eprintln!("usage: wardenfill hotkey-check OLD NEW");
        return 2;
    };
    let (Ok(old), Ok(new)) = (normalize_hotkey(old), normalize_hotkey(new)) else {
        eprintln!("not a valid hotkey");
        return 2;
    };
    let fired: Arc<Mutex<Vec<u32>>> = Arc::default();
    {
        let fired = fired.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state == HotKeyState::Pressed {
                fired.lock().unwrap().push(e.id);
            }
        }));
    }

    struct Reg<'a>(&'a GlobalHotKeyManager);
    impl HotkeyRegistry for Reg<'_> {
        fn register(&mut self, h: &str) -> Result<(), String> {
            let k = HotKey::from_str(h).map_err(|e| e.to_string())?;
            self.0.register(k).map_err(|e| e.to_string())
        }
        fn unregister(&mut self, h: &str) {
            if let Ok(k) = HotKey::from_str(h) {
                let _ = self.0.unregister(k);
            }
        }
    }
    let mut reg = Reg(&manager);
    if let Err(e) = reg.register(&old) {
        println!("couldn't register {old}: {e}");
        return 1;
    }
    let switched = switch_hotkey(&mut reg, &old, &new);
    match &switched {
        Ok(()) => println!("switched {old} -> {new}"),
        Err(m) => println!("switch refused: {m}"),
    }
    pump(0.3);

    let press = |h: &str| -> Option<bool> {
        let id = HotKey::from_str(h).ok()?.id();
        let parts: Vec<&str> = h.split('+').collect();
        let key = parts.last()?.chars().next()?;
        fired.lock().unwrap().clear();
        let ok = wardenfill_macos::keys::press_shortcut(
            key,
            parts.contains(&"cmd"),
            parts.contains(&"ctrl"),
            parts.contains(&"alt"),
            parts.contains(&"shift"),
        );
        if !ok {
            return None;
        }
        pump(0.8);
        let got = fired.lock().unwrap().contains(&id);
        Some(got)
    };
    let old_fired = press(&old);
    let new_fired = press(&new);
    println!(
        "pressed {old}: {}",
        match old_fired {
            Some(true) => "reached wardenfill",
            Some(false) => "nothing",
            None => "couldn't press",
        }
    );
    println!(
        "pressed {new}: {}",
        match new_fired {
            Some(true) => "reached wardenfill",
            Some(false) => "nothing",
            None => "couldn't press",
        }
    );
    let ok = match switched {
        // APP-020: the new hotkey works and the old one doesn't.
        Ok(()) => new_fired == Some(true) && old_fired == Some(false),
        // APP-021: the old hotkey keeps working.
        Err(_) => old_fired == Some(true),
    };
    println!("{}", if ok { "PASS" } else { "FAIL" });
    if ok {
        0
    } else {
        1
    }
}

/// Waits (on another thread) for the picker panel to have keyboard focus,
/// then presses `keys` as real key events.
fn press_when_panel_opens(keys: Vec<wardenfill_core::picker_model::Key>) {
    std::thread::spawn(move || {
        let start = Instant::now();
        while !wardenfill_macos::panel::is_open_and_key() {
            if start.elapsed() > Duration::from_secs(20) {
                eprintln!("The picker panel didn't take keyboard focus within 20 s.");
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(300));
        for k in &keys {
            if !keys::press_picker_key(k) {
                eprintln!("Couldn't press {k:?}");
            }
            std::thread::sleep(Duration::from_millis(120));
        }
    });
}

/// `wardenfill click-frame-field`: clicks the first text field inside a
/// frame of the front browser window (for the Mac checks).
pub fn click_frame_field(delay: u64) -> i32 {
    if !ensure_trusted() {
        return 1;
    }
    countdown(delay, "the browser window");
    let Some(app) = MacPlatform::default().frontmost_app() else {
        eprintln!("No frontmost app.");
        return 1;
    };
    let Some(field) = ax::first_text_field_in_frame(app.pid) else {
        eprintln!(
            "No text field inside a frame in {}'s front window.",
            app.name
        );
        return 1;
    };
    let Some((x, y)) = field.centre() else {
        eprintln!("The field has no position on screen.");
        return 1;
    };
    if !keys::click_at(x, y) {
        eprintln!("Couldn't click.");
        return 1;
    }
    std::thread::sleep(Duration::from_millis(300));
    println!(
        "Clicked the field in a frame at ({x:.0}, {y:.0}) in {}.",
        app.name
    );
    0
}

/// `wardenfill input-source [list [--all] | select ID]`.
pub fn input_source(args: &[String]) -> i32 {
    use wardenfill_macos::input_source as tis;
    match args.first().map(String::as_str) {
        None | Some("current") => {
            println!("{}", tis::current().unwrap_or_else(|| "unknown".into()));
            0
        }
        Some("list") => {
            for id in tis::list(args.get(1).map(String::as_str) == Some("--all")) {
                println!("{id}");
            }
            0
        }
        Some("select") => match args.get(1) {
            Some(id) => match tis::select(id) {
                Ok(()) => {
                    println!("Keyboard set to {id}");
                    0
                }
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            },
            None => {
                eprintln!("input-source select needs an id, e.g. com.apple.keylayout.German");
                2
            }
        },
        Some(other) => {
            eprintln!("unknown input-source action {other:?} (current, list or select)");
            2
        }
    }
}
