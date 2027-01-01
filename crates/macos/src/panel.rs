//! The picker panel for logins and cards (spec: credential-fill, change add-native-picker;
//! spike 0.5). A floating, non-activating panel near the top of the screen:
//! the browser stays the active app, so its field keeps focus once the panel
//! closes. It draws `PickerModel` and feeds it keys; all behaviour lives in
//! the model, which the acceptance tests drive.
//!
//! Called from the menu app's worker thread or from `wardenfill fill` on the
//! main thread. Either way the panel runs on the main thread, in a small
//! event loop of its own until the user picks, cancels or clicks elsewhere.

use std::cell::{Cell, RefCell};
use std::sync::mpsc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertStyle, NSApplication, NSApplicationActivationPolicy, NSBackingStoreType,
    NSButton, NSColor, NSControl, NSControlTextEditingDelegate, NSEvent, NSEventMask,
    NSEventModifierFlags, NSFont, NSLineBreakMode, NSPanel, NSResponder, NSScreen, NSTextField,
    NSTextFieldDelegate, NSTextView, NSView, NSWindow, NSWindowCollectionBehavior,
    NSWindowDelegate, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{
    NSDate, NSDefaultRunLoopMode, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect,
    NSSize, NSString,
};
use wardenfill_core::picker_model::{Key, PickerModel, VISIBLE_ROWS};
use wardenfill_core::platform::{CardPickerRequest, Picker, PickerChoice, PickerRequest};

use crate::edit_keys;

const WIDTH: f64 = 560.0;
const PAD: f64 = 14.0;
const ROW_H: f64 = 34.0;
const SEARCH_H: f64 = 28.0;
const LINE_H: f64 = 18.0;
/// The panel closes by itself after this long without a choice.
const TIMEOUT_SECS: f64 = 120.0;

struct Views {
    title: Retained<NSTextField>,
    notes: Retained<NSTextField>,
    search: Retained<NSTextField>,
    rows: Vec<(Retained<NSTextField>, Retained<NSTextField>)>,
    hints: Retained<NSTextField>,
}

struct Ivars {
    model: RefCell<PickerModel>,
    result: RefCell<Option<PickerChoice>>,
    views: RefCell<Option<Views>>,
    closing: Cell<bool>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and the class has no
    // Drop impl.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WardenfillPickerController"]
    #[ivars = Ivars]
    struct Controller;

    impl Controller {
        #[unsafe(method(rowClicked:))]
        fn row_clicked(&self, sender: &AnyObject) {
            let tag: isize = unsafe { msg_send![sender, tag] };
            self.feed(Key::Click(tag.max(0) as usize));
        }

        #[unsafe(method(copyUsername:))]
        fn copy_username(&self, _sender: Option<&AnyObject>) {
            self.feed(Key::CopyUsername);
        }

        #[unsafe(method(copyPassword:))]
        fn copy_password(&self, _sender: Option<&AnyObject>) {
            self.feed(Key::CopyPassword);
        }

        #[unsafe(method(fillCode:))]
        fn fill_code(&self, _sender: Option<&AnyObject>) {
            self.feed(Key::FillCode);
        }
    }

    unsafe impl NSObjectProtocol for Controller {}

    unsafe impl NSControlTextEditingDelegate for Controller {
        #[unsafe(method(controlTextDidChange:))]
        fn control_text_did_change(&self, _obj: &NSNotification) {
            let text = self
                .ivars()
                .views
                .borrow()
                .as_ref()
                .map(|v| v.search.stringValue().to_string())
                .unwrap_or_default();
            self.ivars().model.borrow_mut().set_query(&text);
            self.render();
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        unsafe fn do_command(
            &self,
            _control: &NSControl,
            _text_view: &NSTextView,
            command: Sel,
        ) -> bool {
            let key = if command == sel!(moveUp:) {
                Some(Key::Up)
            } else if command == sel!(moveDown:) {
                Some(Key::Down)
            } else if command == sel!(insertNewline:) {
                Some(Key::Return)
            } else if command == sel!(cancelOperation:) {
                Some(Key::Escape)
            } else {
                None
            };
            let handled = key.is_some();
            if let Some(k) = key {
                self.feed(k);
            }
            handled
        }
    }

    unsafe impl NSTextFieldDelegate for Controller {}

    unsafe impl NSWindowDelegate for Controller {
        // A click in another window closes the picker without a choice.
        #[unsafe(method(windowDidResignKey:))]
        fn window_did_resign_key(&self, _n: &NSNotification) {
            if !self.ivars().closing.get() {
                self.feed(Key::Escape);
            }
        }
    }
);

define_class!(
    // A button that acts on the first click even when the panel isn't the
    // key window yet, so one click on a row fills it.
    // SAFETY: NSButton has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSButton, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WardenfillFirstMouseButton"]
    pub(crate) struct FirstMouseButton;

    impl FirstMouseButton {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&AnyObject>) -> bool {
            true
        }
    }
);

impl FirstMouseButton {
    pub(crate) fn new(
        mtm: MainThreadMarker,
        frame: NSRect,
        title: &str,
        target: &AnyObject,
        action: Sel,
    ) -> Retained<Self> {
        let b: Retained<Self> = unsafe { msg_send![Self::alloc(mtm), initWithFrame: frame] };
        b.setTitle(&NSString::from_str(title));
        unsafe {
            b.setTarget(Some(target));
            b.setAction(Some(action));
        }
        b
    }
}

define_class!(
    // The picker's window, in which ⌘A, ⌘C, ⌘X and ⌘V work.
    // SAFETY: NSPanel can be subclassed, and the method overridden here has its
    // signature. No Drop impl.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WardenfillPickerPanel"]
    struct PickerPanel;

    impl PickerPanel {
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            // The search box never holds a password.
            edit_keys::edit(self, event, false)
                || unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }
    }
);

impl PickerPanel {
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

impl Controller {
    fn new(mtm: MainThreadMarker, model: PickerModel) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            model: RefCell::new(model),
            result: RefCell::new(None),
            views: RefCell::new(None),
            closing: Cell::new(false),
        });
        unsafe { msg_send![super(this), init] }
    }

    fn feed(&self, key: Key) {
        if self.ivars().result.borrow().is_some() {
            return;
        }
        let choice = self.ivars().model.borrow_mut().key(key);
        match choice {
            Some(c) => *self.ivars().result.borrow_mut() = Some(c),
            None => self.render(),
        }
    }

    fn render(&self) {
        let model = self.ivars().model.borrow();
        let views = self.ivars().views.borrow();
        let Some(v) = views.as_ref() else { return };
        v.title.setStringValue(&NSString::from_str(&model.title()));
        v.notes
            .setStringValue(&NSString::from_str(&model.notes().join(" · ")));
        v.hints.setStringValue(&NSString::from_str(&model.hints()));
        let (top, rows) = model.visible();
        let selected = model.selected();
        for (i, (name, detail)) in v.rows.iter().enumerate() {
            match rows.get(i) {
                Some(item) => {
                    let (n, d) = PickerModel::row_text(item);
                    name.setStringValue(&NSString::from_str(&n));
                    detail.setStringValue(&NSString::from_str(&d));
                    let on = selected == Some(top + i);
                    name.setDrawsBackground(on);
                    detail.setDrawsBackground(on);
                    let (fg, fg2) = if on {
                        (
                            NSColor::alternateSelectedControlTextColor(),
                            NSColor::alternateSelectedControlTextColor(),
                        )
                    } else {
                        (NSColor::labelColor(), NSColor::secondaryLabelColor())
                    };
                    name.setTextColor(Some(&fg));
                    detail.setTextColor(Some(&fg2));
                    name.setHidden(false);
                    detail.setHidden(false);
                }
                None => {
                    name.setHidden(true);
                    detail.setHidden(true);
                }
            }
        }
    }
}

pub(crate) fn label(
    mtm: MainThreadMarker,
    frame: NSRect,
    size: f64,
    secondary: bool,
) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(&NSString::from_str(""), mtm);
    l.setFrame(frame);
    l.setFont(Some(&NSFont::systemFontOfSize(size)));
    l.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    if secondary {
        l.setTextColor(Some(&NSColor::secondaryLabelColor()));
    }
    l.setBackgroundColor(Some(&NSColor::selectedContentBackgroundColor()));
    l
}

fn cmd_button(
    mtm: MainThreadMarker,
    title: &str,
    key: &str,
    action: Sel,
    target: &Controller,
    frame: NSRect,
) -> Retained<FirstMouseButton> {
    let b = FirstMouseButton::new(mtm, frame, title, target, action);
    b.setBezelStyle(objc2_app_kit::NSBezelStyle::Push);
    b.setKeyEquivalent(&NSString::from_str(key));
    b.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
    b.setFrame(frame);
    b.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    b
}

pub(crate) fn ensure_app(mtm: MainThreadMarker) -> Retained<NSApplication> {
    let app = NSApplication::sharedApplication(mtm);
    if !app.isRunning() {
        // `wardenfill fill` from a terminal: no app loop yet.
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();
    }
    app
}

/// The style of every wardenfill panel: it takes the keyboard while the
/// browser stays the active app.
pub(crate) fn panel_style() -> NSWindowStyleMask {
    NSWindowStyleMask::Titled
        | NSWindowStyleMask::FullSizeContentView
        | NSWindowStyleMask::NonactivatingPanel
}

/// What every wardenfill panel has in common, right after it was made.
pub(crate) fn set_up(panel: &NSPanel) {
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    panel.setTitlebarAppearsTransparent(true);
    panel.setFloatingPanel(true);
    panel.setBecomesKeyOnlyIfNeeded(false);
    panel.setHidesOnDeactivate(false);
    panel.setLevel(objc2_app_kit::NSPopUpMenuWindowLevel);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
}

/// Shows the panel near the top of the main screen, with the keyboard.
pub(crate) fn show(app: &NSApplication, mtm: MainThreadMarker, panel: &NSPanel, size: NSSize) {
    if let Some(screen) = NSScreen::mainScreen(mtm) {
        let f = screen.visibleFrame();
        let x = f.origin.x + (f.size.width - size.width) / 2.0;
        let top = f.origin.y + f.size.height * 0.78;
        panel.setFrameOrigin(NSPoint::new(x, top - size.height));
    }
    panel.makeKeyAndOrderFront(None);
    if !panel.isKeyWindow() {
        // macOS didn't give keyboard focus to the panel without activating
        // wardenfill. Typing matters more than keeping the browser active;
        // the engine re-activates the browser before it types.
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        panel.makeKeyAndOrderFront(None);
    }
}

/// Shows the panel and waits for the choice. Main thread only.
static PANEL_KEY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// True while the picker panel is on screen with keyboard focus. The Mac
/// checks wait for it before they press keys (`WARDENFILL_TEST_KEYS`).
pub fn is_open_and_key() -> bool {
    PANEL_KEY.load(std::sync::atomic::Ordering::SeqCst)
}

fn run_panel(mtm: MainThreadMarker, model: PickerModel) -> PickerChoice {
    let app = ensure_app(mtm);
    let for_cards = model.is_for_cards();
    let has_notes = !model.notes().is_empty();
    let ctrl = Controller::new(mtm, model);

    let list_h = ROW_H * VISIBLE_ROWS as f64;
    let notes_h = if has_notes { LINE_H } else { 0.0 };
    let height = PAD + LINE_H + 4.0 + notes_h + 6.0 + SEARCH_H + 8.0 + list_h + 6.0 + 26.0 + PAD;
    let panel = PickerPanel::new(
        mtm,
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, height)),
        panel_style(),
    );
    set_up(&panel);
    panel.setDelegate(Some(ProtocolObject::from_ref(&*ctrl)));

    // Layout, top to bottom (AppKit's origin is bottom left).
    let content = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, height)),
    );
    let inner = WIDTH - 2.0 * PAD;
    let mut y = height - PAD - LINE_H;
    let title = label(
        mtm,
        NSRect::new(NSPoint::new(PAD, y), NSSize::new(inner, LINE_H)),
        13.0,
        false,
    );
    title.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
    content.addSubview(&title);
    y -= 4.0 + notes_h;
    let notes = label(
        mtm,
        NSRect::new(NSPoint::new(PAD, y), NSSize::new(inner, LINE_H)),
        11.0,
        true,
    );
    notes.setHidden(!has_notes);
    content.addSubview(&notes);
    y -= 6.0 + SEARCH_H;
    let search = NSTextField::textFieldWithString(&NSString::from_str(""), mtm);
    search.setFrame(NSRect::new(
        NSPoint::new(PAD, y),
        NSSize::new(inner, SEARCH_H),
    ));
    search.setFont(Some(&NSFont::systemFontOfSize(14.0)));
    search.setPlaceholderString(Some(&NSString::from_str(
        ctrl.ivars().model.borrow().search_hint(),
    )));
    unsafe { search.setDelegate(Some(ProtocolObject::from_ref(&*ctrl))) };
    content.addSubview(&search);
    y -= 8.0;
    let mut rows = Vec::new();
    for i in 0..VISIBLE_ROWS {
        let row_y = y - ROW_H * (i as f64 + 1.0);
        let name = label(
            mtm,
            NSRect::new(NSPoint::new(PAD, row_y + 15.0), NSSize::new(inner, 18.0)),
            13.0,
            false,
        );
        let detail = label(
            mtm,
            NSRect::new(NSPoint::new(PAD, row_y + 1.0), NSSize::new(inner, 15.0)),
            11.0,
            true,
        );
        // A transparent button over the row makes it clickable.
        let hit = FirstMouseButton::new(
            mtm,
            NSRect::new(NSPoint::new(PAD, row_y), NSSize::new(inner, ROW_H)),
            "",
            &ctrl,
            sel!(rowClicked:),
        );
        hit.setTransparent(true);
        hit.setTag(i as isize);
        content.addSubview(&name);
        content.addSubview(&detail);
        content.addSubview(&hit);
        rows.push((name, detail));
    }
    y -= list_h + 6.0 + 22.0;
    // A list of cards has no buttons, and so no shortcuts for them either.
    let buttons: &[(&str, &str, Sel)] = if for_cards {
        &[]
    } else {
        &[
            ("Copy username ⌘1", "1", sel!(copyUsername:)),
            ("Copy password ⌘2", "2", sel!(copyPassword:)),
            ("Fill code ⌘3", "3", sel!(fillCode:)),
        ]
    };
    let bw = 118.0;
    let buttons_w = bw * buttons.len() as f64;
    let hints = label(
        mtm,
        NSRect::new(
            NSPoint::new(PAD, y + 2.0),
            NSSize::new(inner - buttons_w - 6.0, 18.0),
        ),
        11.0,
        true,
    );
    content.addSubview(&hints);
    // ⌘1/⌘2/⌘3 work as key equivalents of these buttons, and they can be clicked.
    let mut bx = WIDTH - PAD - buttons_w;
    for &(t, k, a) in buttons {
        let b = cmd_button(
            mtm,
            t,
            k,
            a,
            &ctrl,
            NSRect::new(NSPoint::new(bx, y), NSSize::new(bw - 4.0, 22.0)),
        );
        content.addSubview(&b);
        bx += bw;
    }
    panel.setContentView(Some(&content));
    *ctrl.ivars().views.borrow_mut() = Some(Views {
        title,
        notes,
        search: search.clone(),
        rows,
        hints,
    });
    ctrl.render();

    show(&app, mtm, &panel, NSSize::new(WIDTH, height));
    panel.makeFirstResponder(Some(&search));
    PANEL_KEY.store(panel.isKeyWindow(), std::sync::atomic::Ordering::SeqCst);

    let deadline = NSDate::dateWithTimeIntervalSinceNow(TIMEOUT_SECS);
    loop {
        if ctrl.ivars().result.borrow().is_some() {
            break;
        }
        if deadline.timeIntervalSinceNow() <= 0.0 {
            *ctrl.ivars().result.borrow_mut() = Some(PickerChoice::Cancelled);
            break;
        }
        let until = NSDate::dateWithTimeIntervalSinceNow(0.1);
        if let Some(ev) = app.nextEventMatchingMask_untilDate_inMode_dequeue(
            NSEventMask::Any,
            Some(&until),
            unsafe { NSDefaultRunLoopMode },
            true,
        ) {
            app.sendEvent(&ev);
        }
    }
    PANEL_KEY.store(false, std::sync::atomic::Ordering::SeqCst);
    ctrl.ivars().closing.set(true);
    panel.setDelegate(None);
    panel.orderOut(None);
    let result = ctrl.ivars().result.borrow_mut().take();
    result.unwrap_or(PickerChoice::Cancelled)
}

fn run_confirm(mtm: MainThreadMarker, message: &str) -> bool {
    let app = ensure_app(mtm);
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str("wardenfill"));
    alert.setInformativeText(&NSString::from_str(message));
    // Cancel is first, so Return answers no.
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    alert.addButtonWithTitle(&NSString::from_str("Fill"));
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    alert.runModal() == objc2_app_kit::NSAlertSecondButtonReturn
}

/// Runs `f` on the main thread and returns its result, from any thread.
fn on_main<T: Send + 'static>(f: impl FnOnce(MainThreadMarker) -> T + Send + 'static) -> T {
    if let Some(mtm) = MainThreadMarker::new() {
        return f(mtm);
    }
    let (tx, rx) = mpsc::channel();
    dispatch2::DispatchQueue::main().exec_async(move || {
        let mtm = MainThreadMarker::new().expect("main queue runs on the main thread");
        let _ = tx.send(f(mtm));
    });
    rx.recv().expect("main thread answered")
}

/// The picker panel. `settings.picker = "dialog"` uses `OsaPicker` instead.
pub struct PanelPicker;

impl Picker for PanelPicker {
    fn pick(&self, request: &PickerRequest) -> PickerChoice {
        let model = PickerModel::new(request.clone());
        on_main(move |mtm| run_panel(mtm, model))
    }

    fn pick_card(&self, request: &CardPickerRequest) -> Option<String> {
        let model = PickerModel::for_cards(request.clone());
        on_main(move |mtm| run_panel(mtm, model)).filled()
    }

    fn confirm(&self, message: &str) -> bool {
        let message = message.to_string();
        on_main(move |mtm| run_confirm(mtm, &message))
    }
}

#[cfg(test)]
mod tests {
    use objc2::ClassType;

    use super::*;

    /// A debug build compares the method with that of AppKit here.
    #[test]
    fn the_picker_class_fits_appkit() {
        // Only the class's own methods: NSWindow has this one too.
        let own = PickerPanel::class().instance_methods();
        assert!(own.iter().any(|m| m.name() == sel!(performKeyEquivalent:)));
    }
}
