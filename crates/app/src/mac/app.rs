//! The menu bar app: status icon and menu, global hotkey, lock on sleep and
//! screen lock, periodic sync. Fills run on a worker thread; the main thread
//! only runs AppKit.

use std::cell::RefCell;
use std::ptr::NonNull;
use std::str::FromStr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use block2::RcBlock;
use dispatch2::DispatchQueue;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSWorkspace,
    NSWorkspaceScreensDidSleepNotification, NSWorkspaceSessionDidResignActiveNotification,
    NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{NSDistributedNotificationCenter, NSNotification, NSString};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{TrayIcon, TrayIconBuilder};
use wardenfill_core::card::CardPart;
use wardenfill_core::engine::{Engine, FillOutcome};
use wardenfill_core::platform::Picker;
use wardenfill_core::platform::Platform;
use wardenfill_core::settings::Settings;
use wardenfill_core::settings_form::{hotkey_symbols, switch_hotkey, HotkeyRegistry};
use wardenfill_core::touchid::{self, TouchIdState};
use wardenfill_core::vault::{Vault, VaultError, VaultStatus};
use wardenfill_macos::panel::PanelPicker;
use wardenfill_macos::picker::OsaPicker;
use wardenfill_macos::save_panel::PanelSaveUi;
use wardenfill_macos::{ax, MacPlatform};

use super::icon;
use crate::save_parts::Interrupts;
use crate::{card_parts, config};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cmd {
    Hotkey,
    /// "Fill a card field": the user says what the focused field is for.
    CardField(CardPart),
    /// "Save a login...", with the value of `Interrupts` at the click.
    Save(u64),
    Unlock,
    Lock,
    LockForSleep,
    /// Sleep or screen lock while locking on sleep is turned off.
    ForgetCard,
    Sync,
    SetupTouchId,
    /// The settings window saved new settings.
    ReloadSettings,
}

#[derive(Debug, Clone, PartialEq)]
enum VaultState {
    Locked,
    Unlocked,
    Problem(String),
}

#[derive(Debug, Clone)]
struct Status {
    vault: VaultState,
    last_sync: Option<SystemTime>,
    logins: Option<usize>,
    touch_id: Option<TouchIdState>,
}

struct Ui {
    tray: TrayIcon,
    state_item: MenuItem,
    sync_item: MenuItem,
    touchid_item: MenuItem,
    hotkey_item: MenuItem,
    login_item: CheckMenuItem,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

fn fmt_time(t: SystemTime) -> String {
    let ago = SystemTime::now()
        .duration_since(t)
        .unwrap_or_default()
        .as_secs();
    match ago {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", ago / 60),
        _ => format!("{} h ago", ago / 3600),
    }
}

fn show_status(s: Status) {
    DispatchQueue::main().exec_async(move || {
        UI.with(|ui| {
            let ui = ui.borrow();
            let Some(ui) = ui.as_ref() else { return };
            let (text, open) = match &s.vault {
                VaultState::Locked => ("Vault: locked".to_string(), false),
                VaultState::Unlocked => (
                    match s.logins {
                        Some(n) => format!("Vault: unlocked ({n} logins)"),
                        None => "Vault: unlocked".to_string(),
                    },
                    true,
                ),
                VaultState::Problem(p) => (format!("Problem: {p}"), false),
            };
            ui.state_item.set_text(text);
            ui.sync_item.set_text(match s.last_sync {
                Some(t) => format!("Last sync: {}", fmt_time(t)),
                None => "Last sync: not yet".into(),
            });
            // APP-040: Touch ID state, and a way to turn it on.
            match &s.touch_id {
                Some(t) if t.ready() => {
                    ui.touchid_item.set_text("Touch ID unlock: on");
                    ui.touchid_item.set_enabled(false);
                }
                Some(TouchIdState::Unsupported(_)) | None => {
                    ui.touchid_item.set_text("Touch ID unlock: not available");
                    ui.touchid_item.set_enabled(false);
                }
                Some(_) => {
                    ui.touchid_item.set_text("Set up Touch ID unlock...");
                    ui.touchid_item.set_enabled(true);
                }
            }
            let _ = ui.tray.set_icon_templated(Some(icon::lock(open)));
        })
    });
}

/// The picker that the settings ask for.
pub(super) fn picker(settings: &Settings) -> Box<dyn Picker> {
    if settings.picker == "dialog" {
        Box::new(OsaPicker)
    } else {
        Box::new(PanelPicker)
    }
}

fn worker(rx: Receiver<Cmd>, interrupts: Interrupts) {
    let settings = config::load_settings();
    let vault = config::vault(&settings);
    let platform = MacPlatform::default();
    let sync_every = Duration::from_secs(u64::from(settings.sync_interval_minutes.max(1)) * 60);
    let mut engine = Engine::new(settings);
    engine.set_recent(config::load_recent());
    engine.set_pins(config::load_pins());
    let mut last_sync_attempt = Instant::now();
    let mut last: Option<Status> = None;
    let check_touch_id = || vault.touch_id().ok();
    let mut touch_id = check_touch_id();

    let mut publish =
        |engine: &Engine, vault_state: VaultState, touch_id: &Option<TouchIdState>| {
            let s = Status {
                vault: vault_state,
                last_sync: engine.last_sync(),
                logins: engine.index_len(),
                touch_id: touch_id.clone(),
            };
            let changed = last.as_ref().is_none_or(|l| {
                l.vault != s.vault
                    || l.last_sync != s.last_sync
                    || l.logins != s.logins
                    || l.touch_id != s.touch_id
            });
            if changed {
                show_status(s.clone());
                last = Some(s);
            }
        };

    let poll = |engine: &mut Engine| -> VaultState {
        match vault.status() {
            Ok(VaultStatus::Unlocked) => VaultState::Unlocked,
            Ok(VaultStatus::Locked) => {
                engine.forget();
                VaultState::Locked
            }
            Err(e) => {
                engine.forget();
                VaultState::Problem(short(&e))
            }
        }
    };

    let state = poll(&mut engine);
    publish(&engine, state, &touch_id);

    loop {
        // APP-001: the icon follows the vault within about 2 seconds.
        let cmd = match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        match cmd {
            Some(press @ (Cmd::Hotkey | Cmd::CardField(_))) => {
                let picker = picker(&engine.settings);
                let out = match press {
                    Cmd::CardField(part) => engine.on_card_field(part, &platform, &vault, &*picker),
                    _ => engine.on_hotkey(&platform, &vault, &*picker),
                };
                if matches!(
                    out,
                    FillOutcome::Filled { .. } | FillOutcome::UsernameOnly { .. }
                ) {
                    config::save_recent(engine.recent());
                }
                if engine.take_pins_changed() {
                    config::save_pins(engine.pins());
                }
            }
            Some(Cmd::Save(count)) => {
                let picker = picker(&engine.settings);
                let ui = PanelSaveUi::new(interrupts.since(count));
                engine.on_save(&platform, &vault, &*picker, &ui);
                if engine.take_pins_changed() {
                    config::save_pins(engine.pins());
                }
            }
            Some(Cmd::Unlock) => match vault.unlock() {
                Ok(()) => {
                    if let Err(e) = engine.sync(&vault) {
                        platform.notify(&format!("Unlocked, but sync failed: {}", short(&e)));
                    }
                    last_sync_attempt = Instant::now();
                }
                Err(VaultError::UnlockCancelled) => {}
                Err(e) => platform.notify(&short(&e)),
            },
            Some(Cmd::Lock) | Some(Cmd::LockForSleep) => {
                if let Err(e) = engine.lock(&vault) {
                    log::warn!("lock failed: {e}");
                }
            }
            Some(Cmd::ForgetCard) => engine.forget_card(),
            Some(Cmd::ReloadSettings) => {
                // The vault client and sleep hooks keep their start-up values.
                engine.settings = config::load_settings();
            }
            Some(Cmd::SetupTouchId) => {
                match touchid::setup(&vault) {
                    Ok(_) => platform.notify(
                        "Touch ID unlock is on. Unlocking the vault now asks for your fingerprint.",
                    ),
                    Err(e) => platform.notify(&e.to_string()),
                }
                touch_id = check_touch_id();
            }
            Some(Cmd::Sync) => {
                last_sync_attempt = Instant::now();
                if let Err(e) = engine.sync(&vault) {
                    platform.notify(&format!("Sync failed: {}", short(&e)));
                }
            }
            None => {}
        }
        let state = poll(&mut engine);
        if state == VaultState::Unlocked && last_sync_attempt.elapsed() > sync_every {
            last_sync_attempt = Instant::now();
            if let Err(e) = engine.sync(&vault) {
                log::warn!("periodic sync failed: {e}");
            }
        }
        publish(&engine, state, &touch_id);
    }
}

fn short(e: &VaultError) -> String {
    let s = e.to_string();
    s.chars().take(90).collect()
}

/// What sleep, a screen lock and a user switch do. The remembered card is
/// forgotten either way; locking the vault forgets it too.
fn on_sleep(lock_on_sleep: bool) -> Cmd {
    if lock_on_sleep {
        Cmd::LockForSleep
    } else {
        Cmd::ForgetCard
    }
}

/// Calls `then` on sleep, a screen lock and a user switch, after counting them
/// in `interrupts`. The counting is done here and not by the worker, which can
/// be waiting for the window that has to close. The observers live as long as
/// what this returns.
pub(super) fn observe_sleep_and_lock(
    interrupts: &Interrupts,
    then: impl Fn() + Clone + 'static,
) -> Vec<objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2::runtime::NSObjectProtocol>>>
{
    let mut keep = Vec::new();
    let make = || {
        let (interrupts, then) = (interrupts.clone(), then.clone());
        RcBlock::new(move |_n: NonNull<NSNotification>| {
            interrupts.add();
            then();
        })
    };
    unsafe {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        for name in [
            NSWorkspaceWillSleepNotification,
            NSWorkspaceScreensDidSleepNotification,
            NSWorkspaceSessionDidResignActiveNotification,
        ] {
            let block = make();
            keep.push(center.addObserverForName_object_queue_usingBlock(
                Some(name),
                None,
                None,
                &block,
            ));
        }
        let dist = NSDistributedNotificationCenter::defaultCenter();
        let block = make();
        let name = NSString::from_str("com.apple.screenIsLocked");
        keep.push(dist.addObserverForName_object_queue_usingBlock(Some(&name), None, None, &block));
    }
    keep
}

pub fn run() -> i32 {
    let Some(mtm) = MainThreadMarker::new() else {
        eprintln!("wardenfill must start on the main thread");
        return 1;
    };
    let settings = config::load_settings();
    if !ax::trusted() {
        // Shows macOS's own prompt with a button to the right pane.
        ax::prompt_for_trust();
    }

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    wardenfill_macos::notice::install();

    let (tx, rx) = mpsc::channel::<Cmd>();
    let interrupts = Interrupts::default();
    {
        let interrupts = interrupts.clone();
        std::thread::spawn(move || worker(rx, interrupts));
    }

    // Menu.
    let state_item = MenuItem::new("Vault: checking...", false, None);
    let sync_item = MenuItem::new("Last sync: not yet", false, None);
    let unlock = MenuItem::with_id("unlock", "Unlock", true, None);
    let lock = MenuItem::with_id("lock", "Lock", true, None);
    let sync_now = MenuItem::with_id("sync", "Sync now", true, None);
    let touchid_item = MenuItem::with_id("touchid", "Touch ID unlock: checking...", false, None);
    let open_settings = MenuItem::with_id("settings", "Settings...", true, None);
    // APP-030: start at login, only from the app bundle.
    let login_state = super::login_item::status();
    let login = CheckMenuItem::with_id(
        "login",
        if login_state == super::login_item::LoginItem::NotBundled {
            "Start at login (needs wardenfill.app)"
        } else {
            "Start at login"
        },
        login_state != super::login_item::LoginItem::NotBundled,
        matches!(
            login_state,
            super::login_item::LoginItem::On | super::login_item::LoginItem::NeedsApproval
        ),
        None,
    );
    let quit = MenuItem::with_id("quit", "Quit wardenfill", true, None);
    let hotkey_label = MenuItem::new(
        format!("Fill: {}", hotkey_symbols(&settings.hotkey)),
        false,
        None,
    );
    let card_menu = Submenu::new("Fill a card field", true);
    for (name, text, _) in card_parts::PARTS {
        let item = MenuItem::with_id(card_parts::menu_id(name), text, true, None);
        let _ = card_menu.append(&item);
    }
    let save = MenuItem::with_id("save", "Save a login...", true, None);
    let menu = Menu::new();
    let _ = menu.append_items(&[
        &state_item,
        &sync_item,
        &hotkey_label,
        &card_menu,
        &save,
        &PredefinedMenuItem::separator(),
        &unlock,
        &lock,
        &sync_now,
        &touchid_item,
        &PredefinedMenuItem::separator(),
        &login,
        &open_settings,
        &quit,
    ]);

    let tray = match TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_icon_templated(icon::lock(false))
        .with_tooltip("wardenfill")
        .build()
    {
        Ok(t) => t,
        Err(e) => {
            eprintln!("couldn't create the menu bar icon: {e}");
            return 1;
        }
    };
    UI.with(|ui| {
        *ui.borrow_mut() = Some(Ui {
            tray,
            state_item,
            sync_item,
            touchid_item,
            hotkey_item: hotkey_label,
            login_item: login,
        })
    });

    {
        let tx = tx.clone();
        let interrupts = interrupts.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            let cmd = match e.id().0.as_str() {
                "unlock" => Some(Cmd::Unlock),
                "lock" => {
                    interrupts.add();
                    Some(Cmd::Lock)
                }
                "save" => Some(Cmd::Save(interrupts.count())),
                "sync" => Some(Cmd::Sync),
                "touchid" => Some(Cmd::SetupTouchId),
                "login" => {
                    use super::login_item::{self, LoginItem};
                    let want = login_item::status() == LoginItem::Off;
                    match login_item::set(want) {
                        Ok(LoginItem::NeedsApproval) => {
                            MacPlatform::default().notify(
                                "Turn wardenfill on in System Settings > General > Login Items.",
                            );
                            login_item::open_settings();
                        }
                        Ok(_) => {}
                        Err(e) => MacPlatform::default()
                            .notify(&format!("Start at login couldn't be changed: {e}")),
                    }
                    let now = login_item::status();
                    UI.with(|ui| {
                        if let Some(ui) = ui.borrow().as_ref() {
                            ui.login_item.set_checked(matches!(
                                now,
                                LoginItem::On | LoginItem::NeedsApproval
                            ));
                        }
                    });
                    None
                }
                "settings" => {
                    match MainThreadMarker::new() {
                        Some(mtm) => super::settings_window::open(mtm, tx.clone()),
                        None => {
                            let tx = tx.clone();
                            DispatchQueue::main().exec_async(move || {
                                if let Some(mtm) = MainThreadMarker::new() {
                                    super::settings_window::open(mtm, tx);
                                }
                            });
                        }
                    }
                    None
                }
                "quit" => std::process::exit(0),
                id => card_parts::from_menu_id(id).map(Cmd::CardField),
            };
            if let Some(c) = cmd {
                let _ = tx.send(c);
            }
        })));
    }

    // Global hotkey.
    let manager = match GlobalHotKeyManager::new() {
        Ok(m) => m,
        Err(e) => {
            eprintln!("couldn't set up the global hotkey: {e}");
            return 1;
        }
    };
    let hotkey = HotKey::from_str(&settings.hotkey)
        .unwrap_or_else(|_| HotKey::from_str("cmd+shift+L").expect("default hotkey"));
    if let Err(e) = manager.register(hotkey) {
        MacPlatform::default().notify(&format!(
            "The fill hotkey {} couldn't be registered: {e}",
            settings.hotkey
        ));
    }
    HOTKEY_ID.store(hotkey.id(), Ordering::SeqCst);
    MANAGER.with(|m| *m.borrow_mut() = Some(manager));
    {
        let tx = tx.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.id == HOTKEY_ID.load(Ordering::SeqCst) && e.state == HotKeyState::Pressed {
                let _ = tx.send(Cmd::Hotkey);
            }
        }));
    }

    let cmd = on_sleep(settings.lock_on_sleep);
    let _observers = observe_sleep_and_lock(&interrupts, move || {
        let _ = tx.send(cmd);
    });
    app.run();
    MANAGER.with(|m| m.borrow_mut().take());
    0
}

static HOTKEY_ID: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static MANAGER: RefCell<Option<GlobalHotKeyManager>> = const { RefCell::new(None) };
}

struct MacHotkeys<'a>(&'a GlobalHotKeyManager);

impl HotkeyRegistry for MacHotkeys<'_> {
    fn register(&mut self, hotkey: &str) -> Result<(), String> {
        let h = HotKey::from_str(hotkey).map_err(|e| e.to_string())?;
        self.0.register(h).map_err(|e| e.to_string())?;
        HOTKEY_ID.store(h.id(), Ordering::SeqCst);
        Ok(())
    }

    fn unregister(&mut self, hotkey: &str) {
        if let Ok(h) = HotKey::from_str(hotkey) {
            let _ = self.0.unregister(h);
        }
    }
}

/// APP-020/021: moves the global hotkey from `old` to `new` (main thread).
/// On failure the old one keeps working and the message says so.
pub fn switch_global_hotkey(old: &str, new: &str) -> Result<(), String> {
    MANAGER.with(|m| {
        let m = m.borrow();
        let Some(manager) = m.as_ref() else {
            return Err("The hotkey manager isn't running.".into());
        };
        switch_hotkey(&mut MacHotkeys(manager), old, new)
    })?;
    UI.with(|ui| {
        if let Some(ui) = ui.borrow().as_ref() {
            ui.hotkey_item
                .set_text(format!("Fill: {}", hotkey_symbols(new)));
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_044_sleep_forgets_the_card_also_with_locking_turned_off() {
        assert_eq!(on_sleep(true), Cmd::LockForSleep);
        assert_eq!(on_sleep(false), Cmd::ForgetCard);
    }

    /// The notifications of this process only: a screen lock comes from a
    /// center that all apps share.
    #[test]
    fn save_026_sleep_and_a_user_switch_count_before_the_worker_hears_of_them() {
        let interrupts = Interrupts::default();
        let clicked = interrupts.count();
        let (tx, rx) = mpsc::channel();
        let _observers = {
            let seen = interrupts.clone();
            observe_sleep_and_lock(&interrupts, move || {
                let _ = tx.send(seen.count());
            })
        };
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        for (i, name) in unsafe {
            [
                NSWorkspaceWillSleepNotification,
                NSWorkspaceScreensDidSleepNotification,
                NSWorkspaceSessionDidResignActiveNotification,
            ]
        }
        .into_iter()
        .enumerate()
        {
            unsafe { center.postNotificationName_object(name, None) };
            assert_eq!(rx.try_recv(), Ok(i as u64 + 1), "{name}");
        }
        assert!(interrupts.since(clicked)());
    }
}
