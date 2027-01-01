//! The settings window (spec: menu-bar-app, change add-native-picker): the
//! fields of `SettingsForm`, checked on Save. Problems are listed in the
//! window and nothing is written until every field is valid. A new hotkey
//! is registered before anything is saved; if macOS refuses it, the old one
//! stays (APP-021).

use std::cell::RefCell;
use std::sync::mpsc::Sender;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSButton, NSColor, NSControlStateValueOn, NSEvent, NSFont,
    NSLineBreakMode, NSResponder, NSTextField, NSView, NSWindow, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{
    NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
};
use wardenfill_core::settings_form::{Field, SettingsForm};
use wardenfill_macos::edit_keys;

use super::app::{switch_global_hotkey, Cmd};
use crate::config;

const FIELDS: [Field; 6] = [
    Field::Hotkey,
    Field::VaultClientPath,
    Field::SyncInterval,
    Field::HttpAllowlist,
    Field::AutoSubmitSites,
    Field::DisabledApps,
];

struct Ivars {
    window: RefCell<Option<Retained<SettingsWindow>>>,
    texts: RefCell<Vec<Retained<NSTextField>>>,
    checks: RefCell<Vec<Retained<NSButton>>>,
    problems: RefCell<Option<Retained<NSTextField>>>,
    tx: Sender<Cmd>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WardenfillSettingsController"]
    #[ivars = Ivars]
    struct Controller;

    impl Controller {
        #[unsafe(method(save:))]
        fn save(&self, _sender: Option<&AnyObject>) {
            self.do_save();
        }

        #[unsafe(method(cancel:))]
        fn cancel(&self, _sender: Option<&AnyObject>) {
            self.close();
        }

        #[unsafe(method(openFile:))]
        fn open_file(&self, _sender: Option<&AnyObject>) {
            let _ = std::process::Command::new("/usr/bin/open")
                .arg("-t")
                .arg(config::settings_path())
                .spawn();
        }
    }

    unsafe impl NSObjectProtocol for Controller {}

    unsafe impl NSWindowDelegate for Controller {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _n: &NSNotification) {
            OPEN.with(|o| *o.borrow_mut() = None);
        }
    }
);

define_class!(
    // The window itself, in which ⌘A, ⌘C, ⌘X and ⌘V work.
    // SAFETY: NSWindow can be subclassed, and the method overridden here has its
    // signature. No Drop impl.
    #[unsafe(super(NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WardenfillSettingsWindow"]
    struct SettingsWindow;

    impl SettingsWindow {
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            // None of the fields holds a password.
            edit_keys::edit(self, event, false)
                || unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }
    }
);

impl SettingsWindow {
    fn new(mtm: MainThreadMarker, content: NSRect, style: NSWindowStyleMask) -> Retained<Self> {
        unsafe {
            msg_send![
                Self::alloc(mtm),
                initWithContentRect: content,
                styleMask: style,
                backing: NSBackingStoreType::Buffered,
                defer: false,
            ]
        }
    }
}

thread_local! {
    static OPEN: RefCell<Option<Retained<Controller>>> = const { RefCell::new(None) };
}

impl Controller {
    fn form(&self) -> SettingsForm {
        let texts = self.ivars().texts.borrow();
        let checks = self.ivars().checks.borrow();
        let t = |i: usize| texts[i].stringValue().to_string();
        let c = |i: usize| checks[i].state() == NSControlStateValueOn;
        SettingsForm {
            hotkey: t(0),
            vault_client_path: t(1),
            sync_interval_minutes: t(2),
            http_allowlist: t(3),
            auto_submit_sites: t(4),
            disabled_apps: t(5),
            lock_on_sleep: c(0),
            copy_totp_after_fill: c(1),
            use_dialog_picker: c(2),
        }
    }

    fn show_problems(&self, lines: &[String]) {
        if let Some(p) = self.ivars().problems.borrow().as_ref() {
            p.setStringValue(&NSString::from_str(&lines.join("\n")));
        }
    }

    fn do_save(&self) {
        let current = config::load_settings();
        let new = match self.form().apply(&current) {
            Ok(s) => s,
            Err(errors) => {
                let lines: Vec<String> = errors
                    .iter()
                    .map(|e| format!("{}: {}", e.field.label(), e.message))
                    .collect();
                self.show_problems(&lines);
                return;
            }
        };
        if let Err(m) = switch_global_hotkey(&current.hotkey, &new.hotkey) {
            self.show_problems(&[m]);
            return;
        }
        if let Err(e) = config::save_settings(&new) {
            self.show_problems(&[format!("Couldn't save the settings: {e}")]);
            return;
        }
        let _ = self.ivars().tx.send(Cmd::ReloadSettings);
        self.close();
    }

    fn close(&self) {
        let w = self.ivars().window.borrow().clone();
        if let Some(w) = w {
            w.close();
        }
    }
}

fn label(
    mtm: MainThreadMarker,
    text: &str,
    frame: NSRect,
    size: f64,
    secondary: bool,
) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    l.setFrame(frame);
    l.setFont(Some(&NSFont::systemFontOfSize(size)));
    if secondary {
        l.setTextColor(Some(&NSColor::secondaryLabelColor()));
    }
    l
}

/// Opens the settings window, or brings the open one to the front.
pub fn open(mtm: MainThreadMarker, tx: Sender<Cmd>) {
    let app = NSApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    if let Some(w) = OPEN.with(|o| {
        o.borrow()
            .as_ref()
            .and_then(|c| c.ivars().window.borrow().clone())
    }) {
        w.makeKeyAndOrderFront(None);
        return;
    }

    let settings = config::load_settings();
    let form = SettingsForm::from_settings(&settings);
    let ctrl: Retained<Controller> = {
        let this = Controller::alloc(mtm).set_ivars(Ivars {
            window: RefCell::new(None),
            texts: RefCell::new(Vec::new()),
            checks: RefCell::new(Vec::new()),
            problems: RefCell::new(None),
            tx,
        });
        unsafe { msg_send![super(this), init] }
    };

    let (w, h) = (620.0, 520.0);
    let window = SettingsWindow::new(
        mtm,
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, h)),
        NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
    );
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str("wardenfill settings"));
    window.setDelegate(Some(ProtocolObject::from_ref(&*ctrl)));
    let content = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, h)),
    );

    let values = [
        &form.hotkey,
        &form.vault_client_path,
        &form.sync_interval_minutes,
        &form.http_allowlist,
        &form.auto_submit_sites,
        &form.disabled_apps,
    ];
    let label_w = 210.0;
    let field_x = 20.0 + label_w + 10.0;
    let field_w = w - field_x - 20.0;
    let mut y = h - 50.0;
    let mut texts = Vec::new();
    for (field, value) in FIELDS.iter().zip(values) {
        let l = label(
            mtm,
            field.label(),
            NSRect::new(NSPoint::new(20.0, y + 3.0), NSSize::new(label_w, 18.0)),
            13.0,
            false,
        );
        content.addSubview(&l);
        let t = NSTextField::textFieldWithString(&NSString::from_str(value), mtm);
        t.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_w, 24.0),
        ));
        t.setPlaceholderString(Some(&NSString::from_str(field.hint())));
        content.addSubview(&t);
        let hint = label(
            mtm,
            field.hint(),
            NSRect::new(NSPoint::new(field_x, y - 17.0), NSSize::new(field_w, 15.0)),
            11.0,
            true,
        );
        content.addSubview(&hint);
        texts.push(t);
        y -= 50.0;
    }
    let mut checks = Vec::new();
    for (title, on) in [
        (
            "Lock the vault when the Mac sleeps or the screen locks",
            form.lock_on_sleep,
        ),
        (
            "Copy the one-time code after filling a login that has one",
            form.copy_totp_after_fill,
        ),
        (
            "Use the plain macOS dialog instead of the picker panel",
            form.use_dialog_picker,
        ),
    ] {
        let b = unsafe {
            NSButton::checkboxWithTitle_target_action(&NSString::from_str(title), None, None, mtm)
        };
        b.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_w, 22.0),
        ));
        b.setState(if on { NSControlStateValueOn } else { 0 });
        content.addSubview(&b);
        checks.push(b);
        y -= 26.0;
    }
    let problems = label(
        mtm,
        "",
        NSRect::new(NSPoint::new(20.0, 56.0), NSSize::new(w - 40.0, y - 56.0)),
        12.0,
        false,
    );
    problems.setTextColor(Some(&NSColor::systemRedColor()));
    problems.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
    content.addSubview(&problems);
    let note = label(
        mtm,
        "A new vault client path is used after wardenfill restarts. Apps to add go in the settings file.",
        NSRect::new(NSPoint::new(20.0, 40.0), NSSize::new(w - 40.0, 15.0)),
        11.0,
        true,
    );
    content.addSubview(&note);

    let button = |title: &str, action, x: f64, key: &str| {
        let b = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                Some(&ctrl),
                Some(action),
                mtm,
            )
        };
        b.setFrame(NSRect::new(NSPoint::new(x, 8.0), NSSize::new(130.0, 28.0)));
        b.setKeyEquivalent(&NSString::from_str(key));
        content.addSubview(&b);
    };
    button("Open settings file", sel!(openFile:), 20.0, "");
    button("Cancel", sel!(cancel:), w - 290.0, "\u{1b}");
    button("Save", sel!(save:), w - 150.0, "\r");

    window.setContentView(Some(&content));
    *ctrl.ivars().window.borrow_mut() = Some(window.clone());
    *ctrl.ivars().texts.borrow_mut() = texts;
    *ctrl.ivars().checks.borrow_mut() = checks;
    *ctrl.ivars().problems.borrow_mut() = Some(problems);
    window.center();
    window.makeKeyAndOrderFront(None);
    OPEN.with(|o| *o.borrow_mut() = Some(ctrl));
}

#[cfg(test)]
mod tests {
    use objc2::ClassType;

    use super::*;

    /// A debug build compares the method with that of AppKit here.
    #[test]
    fn the_window_class_fits_appkit() {
        // Only the class's own methods: NSWindow has this one too.
        let own = SettingsWindow::class().instance_methods();
        assert!(own.iter().any(|m| m.name() == sel!(performKeyEquivalent:)));
    }
}
