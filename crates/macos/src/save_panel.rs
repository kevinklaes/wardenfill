//! The window for saving a login (spec: login-save): the form, the choice
//! between several entries, and the confirm. It shows the models of
//! `save_model` and passes keys and texts on; what they do is decided there.
//!
//! One panel class for all three, built like the picker's: the browser stays
//! the active app. Unlike the picker, a click elsewhere doesn't close it, so
//! that a password can be fetched from another app. It closes by itself on an
//! interrupt and when the time is over. The confirm isn't an `NSAlert`,
//! because nothing can close that from outside.
//!
//! **The limit of wiping:** a typed password passes through AppKit's own
//! strings, which nobody can wipe. It is copied once, into wiped memory, when
//! the user goes on. On every way out the fields are emptied first.

use std::cell::{Cell, OnceCell, RefCell};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;

use block2::RcBlock;
use core_foundation_sys::runloop::{CFRunLoopGetMain, CFRunLoopWakeUp};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSColor, NSComboBox, NSComboBoxDelegate, NSControl,
    NSControlStateValueOff, NSControlStateValueOn, NSControlTextEditingDelegate, NSEvent,
    NSEventMask, NSEventModifierFlags, NSEventType, NSFloatingWindowLevel, NSFont, NSPanel,
    NSResponder, NSScrollView, NSSecureTextField, NSTextField, NSTextFieldDelegate, NSTextView,
    NSView, NSWindow,
};
use objc2_foundation::{
    NSDate, NSDefaultRunLoopMode, NSNotification, NSObject, NSPoint, NSRect, NSRunLoop,
    NSRunLoopCommonModes, NSSize, NSString, NSTimer,
};
use wardenfill_core::save::{
    Closed, PasswordWay, SaveAnswer, SaveChoice, SaveConfirm, SaveInput, SaveRequest, SaveTarget,
    SaveUi,
};
use wardenfill_core::save_model::{Key, QuestionModel, SaveModel};
use zeroize::Zeroizing;

use crate::panel::{ensure_app, label, panel_style, set_up, show, FirstMouseButton};

const WIDTH: f64 = 480.0;
const PAD: f64 = 16.0;
const INNER: f64 = WIDTH - 2.0 * PAD;
const LINE_H: f64 = 18.0;
const FIELD_H: f64 = 26.0;
const BUTTON_H: f64 = 28.0;
const ROW_H: f64 = 36.0;
/// More entries than this are scrolled. Half a row shows that there are more.
const ROWS: f64 = 6.5;
/// How often the window looks at the time and at the interrupt.
const LOOK_SECS: f64 = 0.1;

type Interrupted = Arc<dyn Fn() -> bool + Send + Sync>;

/// The behaviour of the window that is open.
enum Model {
    Form(SaveModel),
    Choice(QuestionModel<SaveTarget>),
    Confirm(QuestionModel<SaveAnswer>),
}

enum Answer {
    Form(SaveInput),
    Choice(SaveTarget),
    Confirm(SaveAnswer),
}

type Outcome = Result<Answer, Closed>;

impl Model {
    fn key(&mut self, key: Key) -> Option<Outcome> {
        Some(match self {
            Self::Form(m) => m.key(key)?.map(Answer::Form),
            Self::Choice(m) => m.key(key)?.map(Answer::Choice),
            Self::Confirm(m) => m.key(key)?.map(Answer::Confirm),
        })
    }

    fn tick(&mut self, now: Instant, interrupted: bool) -> Option<Closed> {
        match self {
            Self::Form(m) => m.tick(now, interrupted),
            Self::Choice(m) => m.tick(now, interrupted),
            Self::Confirm(m) => m.tick(now, interrupted),
        }
    }
}

/// What to draw.
enum Content {
    Form(SaveRequest),
    Choice(SaveChoice),
    Confirm(SaveConfirm),
}

/// Which way the answers of a question are laid out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    /// The entries, from top to bottom.
    Rows,
    /// The buttons, from right to left, so that Cancel is at the right end.
    /// There, the second click of a double click on the form's button cancels.
    Buttons,
}

/// The key of a question for a key press. The keyboard's own key codes, which
/// don't depend on its layout.
fn question_key(
    code: u16,
    flags: NSEventModifierFlags,
    repeat: bool,
    layout: Layout,
) -> Option<Key> {
    use NSEventModifierFlags as F;
    if flags.intersects(F::Command | F::Option | F::Control) {
        return None;
    }
    let rows = layout == Layout::Rows;
    match code {
        // Return and Enter. Held down since the form, they answer nothing.
        36 | 76 if !repeat => Some(Key::Return),
        53 => Some(Key::Escape),
        48 if flags.contains(F::Shift) => Some(Key::Previous),
        48 => Some(Key::Next),
        126 if rows => Some(Key::Previous),
        125 if rows => Some(Key::Next),
        123 if !rows => Some(Key::Next),
        124 if !rows => Some(Key::Previous),
        _ => None,
    }
}

/// The key of the form for a command of the field in focus. While the list of
/// usernames is open, Return and Escape belong to the list.
fn form_key(command: Sel, list_open: bool) -> Option<Key> {
    if list_open {
        None
    } else if command == sel!(insertNewline:) {
        Some(Key::Return)
    } else if command == sel!(cancelOperation:) {
        Some(Key::Escape)
    } else {
        None
    }
}

/// What ⌘V, ⌘X, ⌘C and ⌘A do in the field in focus. Usually the main menu does
/// this, but wardenfill has none. Nothing is copied out of the password field.
fn edit_action(characters: &str, flags: NSEventModifierFlags, in_password: bool) -> Option<Sel> {
    use NSEventModifierFlags as F;
    if flags.intersection(F::Command | F::Option | F::Control | F::Shift) != F::Command {
        return None;
    }
    // Upper case with Caps Lock.
    match characters.to_lowercase().as_str() {
        "v" => Some(sel!(paste:)),
        "a" => Some(sel!(selectAll:)),
        "x" if !in_password => Some(sel!(cut:)),
        "c" if !in_password => Some(sel!(copy:)),
        _ => None,
    }
}

struct FormViews {
    username: Retained<NSComboBox>,
    generate: Retained<NSButton>,
    length: Retained<NSTextField>,
    symbols: Retained<NSButton>,
    typing: Retained<NSButton>,
    password: Retained<NSSecureTextField>,
    problem: Retained<NSTextField>,
}

struct Row {
    name: Retained<NSTextField>,
    detail: Retained<NSTextField>,
    hit: Retained<FirstMouseButton>,
}

enum Views {
    Form(FormViews),
    Choice(Vec<Row>),
    Confirm(Vec<Retained<NSButton>>),
}

struct Ivars {
    model: RefCell<Model>,
    interrupted: Interrupted,
    outcome: RefCell<Option<Outcome>>,
    views: OnceCell<Views>,
    timer: OnceCell<Retained<NSTimer>>,
    /// The list of usernames is open.
    list_open: Cell<bool>,
}

define_class!(
    // SAFETY: NSPanel can be subclassed, and the two methods of it that are
    // overridden here have its signatures. No Drop impl.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WardenfillSavePanel"]
    #[ivars = Ivars]
    struct SavePanel;

    impl SavePanel {
        // A question gets every key here, before a button can take it.
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            let layout = match self.ivars().views.get() {
                Some(Views::Choice(_)) => Layout::Rows,
                Some(Views::Confirm(_)) => Layout::Buttons,
                _ => return unsafe { msg_send![super(self), sendEvent: event] },
            };
            if event.r#type() != NSEventType::KeyDown {
                return unsafe { msg_send![super(self), sendEvent: event] };
            }
            let (code, flags) = (event.keyCode(), event.modifierFlags());
            if let Some(key) = question_key(code, flags, event.isARepeat(), layout) {
                self.feed(key);
            }
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            // Return and Escape are also the keys of the form's buttons. In
            // the open list of usernames they aren't for these.
            self.edit(event)
                || (!self.ivars().list_open.get()
                    && unsafe { msg_send![super(self), performKeyEquivalent: event] })
        }

        #[unsafe(method(look:))]
        fn look_again(&self, _timer: &AnyObject) {
            self.look();
        }

        #[unsafe(method(goOn:))]
        fn go_on(&self, _sender: Option<&AnyObject>) {
            self.feed(Key::Return);
        }

        #[unsafe(method(giveUp:))]
        fn give_up(&self, _sender: Option<&AnyObject>) {
            self.feed(Key::Escape);
        }

        #[unsafe(method(answerClicked:))]
        fn answer_clicked(&self, sender: &NSButton) {
            if let Ok(i) = usize::try_from(sender.tag()) {
                self.feed(Key::Click(i));
            }
        }

        #[unsafe(method(generateClicked:))]
        fn generate_clicked(&self, _sender: Option<&AnyObject>) {
            self.set_way(PasswordWay::Generate);
        }

        #[unsafe(method(typeClicked:))]
        fn type_clicked(&self, _sender: Option<&AnyObject>) {
            self.set_way(PasswordWay::Type);
        }

        #[unsafe(method(symbolsClicked:))]
        fn symbols_clicked(&self, sender: &NSButton) {
            if let Model::Form(m) = &mut *self.ivars().model.borrow_mut() {
                m.set_symbols(sender.state() == NSControlStateValueOn);
            }
        }
    }

    unsafe impl NSObjectProtocol for SavePanel {}

    unsafe impl NSControlTextEditingDelegate for SavePanel {
        // The password isn't copied here, only once the user goes on.
        #[unsafe(method(controlTextDidChange:))]
        fn control_text_did_change(&self, _n: &NSNotification) {
            self.pass_open_texts();
            self.render();
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        unsafe fn do_command(
            &self,
            _control: &NSControl,
            _text_view: &NSTextView,
            command: Sel,
        ) -> bool {
            match form_key(command, self.ivars().list_open.get()) {
                Some(key) => {
                    self.feed(key);
                    true
                }
                None => false,
            }
        }
    }

    unsafe impl NSTextFieldDelegate for SavePanel {}

    unsafe impl NSComboBoxDelegate for SavePanel {
        #[unsafe(method(comboBoxWillPopUp:))]
        fn list_opens(&self, _n: &NSNotification) {
            self.ivars().list_open.set(true);
        }

        #[unsafe(method(comboBoxWillDismiss:))]
        fn list_closes(&self, _n: &NSNotification) {
            self.ivars().list_open.set(false);
        }
    }
);

/// The text of a field, copied once into memory that is wiped.
fn text_of(field: &NSTextField) -> Zeroizing<String> {
    autoreleasepool(|pool| {
        let text = field.stringValue();
        // SAFETY: the text doesn't leave this pool, which is the innermost.
        Zeroizing::new(unsafe { text.to_str(pool) }.to_owned())
    })
}

fn set_on(button: &NSButton, on: bool) {
    button.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
}

impl SavePanel {
    fn new(mtm: MainThreadMarker, model: Model, interrupted: Interrupted) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            model: RefCell::new(model),
            interrupted,
            outcome: RefCell::new(None),
            views: OnceCell::new(),
            timer: OnceCell::new(),
            list_open: Cell::new(false),
        });
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, 100.0));
        // SAFETY: the designated initializer of NSPanel, with its types.
        let panel: Retained<Self> = unsafe {
            msg_send![
                super(this),
                initWithContentRect: frame,
                styleMask: panel_style(),
                backing: NSBackingStoreType::Buffered,
                defer: false,
            ]
        };
        set_up(&panel);
        // Lower than the picker: this one stays while the user is in another
        // app, and its list of usernames has to appear above it.
        panel.setLevel(NSFloatingWindowLevel);
        panel
    }

    fn is_done(&self) -> bool {
        self.ivars().outcome.borrow().is_some()
    }

    /// The form's texts that aren't secret.
    fn pass_open_texts(&self) {
        let Some(Views::Form(v)) = self.ivars().views.get() else {
            return;
        };
        let (username, length) = (text_of(&v.username), text_of(&v.length));
        if let Model::Form(m) = &mut *self.ivars().model.borrow_mut() {
            m.set_username(&username);
            m.set_length(&length);
        }
    }

    /// The typed password, if one is to be typed.
    fn pass_password(&self) {
        let Some(Views::Form(v)) = self.ivars().views.get() else {
            return;
        };
        if let Model::Form(m) = &mut *self.ivars().model.borrow_mut() {
            if m.way() == PasswordWay::Type {
                m.set_password(text_of(&v.password));
            }
        }
    }

    fn set_way(&self, way: PasswordWay) {
        let Some(Views::Form(v)) = self.ivars().views.get() else {
            return;
        };
        let way = match &mut *self.ivars().model.borrow_mut() {
            Model::Form(m) => {
                m.set_way(way);
                m.way()
            }
            _ => return,
        };
        // A field that is switched off can't keep the focus.
        if way == PasswordWay::Generate {
            self.makeFirstResponder(Some(&v.username));
        }
        self.render();
        if way == PasswordWay::Type {
            self.makeFirstResponder(Some(&v.password));
        }
    }

    /// ⌘V and the like. True if it was one of them.
    fn edit(&self, event: &NSEvent) -> bool {
        let Some(Views::Form(v)) = self.ivars().views.get() else {
            return false;
        };
        let characters = event.characters().map(|c| c.to_string());
        let in_password = v.password.currentEditor().is_some();
        let action = edit_action(
            &characters.unwrap_or_default(),
            event.modifierFlags(),
            in_password,
        );
        match (action, self.firstResponder()) {
            // SAFETY: the actions are standard ones that take a sender.
            (Some(action), Some(field)) => unsafe { field.tryToPerform_with(action, None) },
            _ => false,
        }
    }

    fn feed(&self, key: Key) {
        // Not only the timer looks: what comes after a lock isn't an answer.
        self.look();
        if self.is_done() {
            return;
        }
        if key == Key::Return {
            self.pass_open_texts();
            self.pass_password();
        }
        let outcome = self.ivars().model.borrow_mut().key(key);
        match outcome {
            Some(outcome) => self.finish(outcome),
            None => self.render(),
        }
    }

    /// Closes the window if the time is over or something interrupted.
    fn look(&self) {
        if self.is_done() {
            return;
        }
        let interrupted = (self.ivars().interrupted)();
        let why = self
            .ivars()
            .model
            .borrow_mut()
            .tick(Instant::now(), interrupted);
        if let Some(why) = why {
            self.finish(Err(why));
        }
    }

    /// The only way out: empties the fields, then closes the window.
    fn finish(&self, outcome: Outcome) {
        *self.ivars().outcome.borrow_mut() = Some(outcome);
        if let Some(Views::Form(v)) = self.ivars().views.get() {
            let empty = NSString::from_str("");
            v.password.setStringValue(&empty);
            v.username.setStringValue(&empty);
        }
        if let Some(timer) = self.ivars().timer.get() {
            timer.invalidate();
        }
        // Ends the system's protected typing of a password field, too.
        self.makeFirstResponder(None);
        self.orderOut(None);
    }

    fn render(&self) {
        let model = self.ivars().model.borrow();
        match (&*model, self.ivars().views.get()) {
            (Model::Form(m), Some(Views::Form(v))) => {
                let generate = m.way() == PasswordWay::Generate;
                set_on(&v.generate, generate);
                set_on(&v.typing, !generate);
                v.generate.setEnabled(m.can_generate());
                v.length.setEnabled(generate);
                v.symbols.setEnabled(generate);
                set_on(&v.symbols, m.symbols());
                v.password.setEnabled(!generate);
                v.problem
                    .setStringValue(&NSString::from_str(m.problem().unwrap_or_default()));
            }
            (Model::Choice(m), Some(Views::Choice(rows))) => {
                for (i, row) in rows.iter().enumerate() {
                    let on = m.selected() == Some(i);
                    row.name.setDrawsBackground(on);
                    row.detail.setDrawsBackground(on);
                    let selected = NSColor::alternateSelectedControlTextColor;
                    let (name, detail) = if on {
                        (selected(), selected())
                    } else {
                        (NSColor::labelColor(), NSColor::secondaryLabelColor())
                    };
                    row.name.setTextColor(Some(&name));
                    row.detail.setTextColor(Some(&detail));
                    if on {
                        row.hit.scrollRectToVisible(row.hit.bounds());
                    }
                }
            }
            (Model::Confirm(m), Some(Views::Confirm(buttons))) => {
                // The button with this key is drawn as the default one.
                for (i, button) in buttons.iter().enumerate() {
                    let key = if m.selected() == Some(i) { "\r" } else { "" };
                    button.setKeyEquivalent(&NSString::from_str(key));
                }
            }
            _ => {}
        }
    }

    fn build(&self, mtm: MainThreadMarker, content: &Content) -> NSSize {
        let mut column = Column::new(mtm);
        let views = match content {
            Content::Form(request) => self.build_form(mtm, request, &mut column),
            Content::Choice(choice) => self.build_choice(mtm, choice, &mut column),
            Content::Confirm(confirm) => self.build_confirm(mtm, confirm, &mut column),
        };
        let size = column.fill(self);
        self.recalculateKeyViewLoop();
        let _ = self.ivars().views.set(views);
        self.render();
        size
    }

    fn build_form(
        &self,
        mtm: MainThreadMarker,
        request: &SaveRequest,
        column: &mut Column,
    ) -> Views {
        let model = self.ivars().model.borrow();
        let Model::Form(m) = &*model else {
            unreachable!("the form has the form's model");
        };
        // The whole host, on several lines if need be: its end counts.
        column.text(&m.title(), Text::Bold);
        if !m.notes().is_empty() {
            column.text(&m.notes().join(" · "), Text::Small);
        }
        column.next(8.0);

        column.text("Username (can stay empty)", Text::Small);
        let username = NSComboBox::new(mtm);
        for name in &request.usernames {
            // SAFETY: a string is a valid item.
            unsafe { username.addItemWithObjectValue(&NSString::from_str(name)) };
        }
        username.setCompletes(false);
        unsafe { username.setDelegate(Some(ProtocolObject::from_ref(self))) };
        column.add(&username, 0.0, INNER, FIELD_H);
        column.next(FIELD_H + 10.0);

        let radio = |title: &str, action: Sel, key: &str| {
            let title = NSString::from_str(title);
            let b = unsafe {
                NSButton::radioButtonWithTitle_target_action(&title, Some(self), Some(action), mtm)
            };
            b.setKeyEquivalent(&NSString::from_str(key));
            b.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
            b
        };
        let generate = radio("Generate a password ⌘1", sel!(generateClicked:), "1");
        column.add(&generate, 0.0, INNER, LINE_H);
        column.next(LINE_H + 4.0);
        if let Some(hint) = m.generate_hint() {
            column.text(hint, Text::Small);
        }
        let caption = label(mtm, NSRect::ZERO, 12.0, false);
        caption.setStringValue(&NSString::from_str("Length (8 to 64)"));
        column.add(&caption, 20.0, 110.0, LINE_H);
        let length = m.length().map(|n| n.to_string()).unwrap_or_default();
        let length = NSTextField::textFieldWithString(&NSString::from_str(&length), mtm);
        unsafe { length.setDelegate(Some(ProtocolObject::from_ref(self))) };
        column.add(&length, 132.0, 48.0, 22.0);
        let title = NSString::from_str("Symbols");
        let symbols = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &title,
                Some(self),
                Some(sel!(symbolsClicked:)),
                mtm,
            )
        };
        column.add(&symbols, 200.0, 120.0, LINE_H);
        column.next(32.0);

        let typing = radio("Type the password ⌘2", sel!(typeClicked:), "2");
        column.add(&typing, 0.0, INNER, LINE_H);
        column.next(LINE_H + 4.0);
        let password = NSSecureTextField::new(mtm);
        unsafe { password.setDelegate(Some(ProtocolObject::from_ref(self))) };
        column.add(&password, 20.0, INNER - 20.0, 24.0);
        column.next(24.0 + 8.0);

        let problem = label(mtm, NSRect::ZERO, 12.0, false);
        problem.setTextColor(Some(&NSColor::systemRedColor()));
        column.add(&problem, 0.0, INNER, LINE_H);
        column.next(LINE_H + 8.0);

        let go_on = self.push_button(mtm, "Continue", sel!(goOn:));
        go_on.setKeyEquivalent(&NSString::from_str("\r"));
        let cancel = self.push_button(mtm, "Cancel", sel!(giveUp:));
        cancel.setKeyEquivalent(&NSString::from_str("\u{1b}"));
        column.buttons(&[go_on, cancel]);

        Views::Form(FormViews {
            username,
            generate,
            length,
            symbols,
            typing,
            password,
            problem,
        })
    }

    fn build_choice(
        &self,
        mtm: MainThreadMarker,
        choice: &SaveChoice,
        column: &mut Column,
    ) -> Views {
        column.text(&choice.title(), Text::Bold);
        column.next(6.0);
        // In the order of the model: the entries, then the new login.
        let mut texts: Vec<(&str, &str)> = Vec::new();
        for entry in &choice.entries {
            texts.push((&entry.name, entry.folder.as_deref().unwrap_or("No folder")));
        }
        texts.push(("A new login", &choice.host));

        let height = ROW_H * texts.len() as f64;
        let list = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(INNER, height)),
        );
        let mut rows = Vec::new();
        for (i, (name, detail)) in texts.into_iter().enumerate() {
            let y = height - ROW_H * (i as f64 + 1.0);
            let line = |y, h| NSRect::new(NSPoint::new(0.0, y), NSSize::new(INNER, h));
            let row = Row {
                name: label(mtm, line(y + 17.0, 18.0), 13.0, false),
                detail: label(mtm, line(y + 2.0, 15.0), 11.0, true),
                // Not drawn, but it can be clicked, and VoiceOver reads it.
                hit: FirstMouseButton::new(
                    mtm,
                    line(y, ROW_H),
                    &format!("{name}, {detail}"),
                    self,
                    sel!(answerClicked:),
                ),
            };
            row.name.setStringValue(&NSString::from_str(name));
            row.detail.setStringValue(&NSString::from_str(detail));
            row.hit.setTransparent(true);
            row.hit.setRefusesFirstResponder(true);
            row.hit.setTag(i as isize);
            list.addSubview(&row.name);
            list.addSubview(&row.detail);
            list.addSubview(&row.hit);
            rows.push(row);
        }
        let scroll = NSScrollView::new(mtm);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDocumentView(Some(&list));
        let shown = height.min(ROW_H * ROWS);
        column.add(&scroll, 0.0, INNER, shown);
        column.next(shown + 12.0);
        let cancel = self.push_button(mtm, "Cancel", sel!(giveUp:));
        cancel.setRefusesFirstResponder(true);
        column.buttons(&[cancel]);
        Views::Choice(rows)
    }

    fn build_confirm(
        &self,
        mtm: MainThreadMarker,
        confirm: &SaveConfirm,
        column: &mut Column,
    ) -> Views {
        column.text(&confirm.question(), Text::Bold);
        for warning in confirm.warnings() {
            column.text(&warning, Text::Normal);
        }
        column.next(8.0);
        let mut buttons = Vec::new();
        for (i, b) in confirm.buttons().iter().enumerate() {
            let button = self.push_button(mtm, b.label, sel!(answerClicked:));
            button.setRefusesFirstResponder(true);
            button.setTag(i as isize);
            buttons.push(button);
        }
        column.buttons(&buttons);
        Views::Confirm(buttons)
    }

    fn push_button(&self, mtm: MainThreadMarker, title: &str, action: Sel) -> Retained<NSButton> {
        let title = NSString::from_str(title);
        unsafe { NSButton::buttonWithTitle_target_action(&title, Some(self), Some(action), mtm) }
    }

    /// Looks again and again, also while a list or a button that is held down
    /// has an event loop of its own.
    fn start_timer(&self) {
        // SAFETY: `look:` takes the timer. The timer keeps this panel alive
        // until `finish` stops it.
        let timer = unsafe {
            NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
                LOOK_SECS,
                self,
                sel!(look:),
                None,
                true,
            )
        };
        unsafe { NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
        let _ = self.ivars().timer.set(timer);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Text {
    Bold,
    Normal,
    Small,
}

/// Lays out views from top to bottom. AppKit counts from the bottom, so they
/// get their places once the height is known.
struct Column {
    mtm: MainThreadMarker,
    y: f64,
    views: Vec<(Retained<NSView>, NSRect)>,
}

impl Column {
    fn new(mtm: MainThreadMarker) -> Self {
        Self {
            mtm,
            y: PAD,
            views: Vec::new(),
        }
    }

    /// Puts a view here, `x` from the left margin.
    fn add(&mut self, view: &NSView, x: f64, width: f64, height: f64) {
        let place = NSRect::new(NSPoint::new(PAD + x, self.y), NSSize::new(width, height));
        self.views.push((view.retain(), place));
    }

    fn next(&mut self, height: f64) {
        self.y += height;
    }

    /// A text on as many lines as it needs. Nothing is cut off.
    fn text(&mut self, text: &str, style: Text) {
        let view = NSTextField::wrappingLabelWithString(&NSString::from_str(text), self.mtm);
        view.setSelectable(false);
        let font = match style {
            Text::Bold => NSFont::boldSystemFontOfSize(13.0),
            Text::Normal => NSFont::systemFontOfSize(12.0),
            Text::Small => NSFont::systemFontOfSize(11.0),
        };
        view.setFont(Some(&font));
        if style == Text::Small {
            view.setTextColor(Some(&NSColor::secondaryLabelColor()));
        }
        let height = view.sizeThatFits(NSSize::new(INNER, 10_000.0)).height;
        let height = height.ceil().max(LINE_H);
        self.add(&view, 0.0, INNER, height);
        self.next(height + 4.0);
    }

    /// The buttons at the end, from right to left.
    fn buttons(&mut self, buttons: &[Retained<NSButton>]) {
        let mut right = INNER;
        for button in buttons {
            let width = button.fittingSize().width.ceil().max(80.0);
            self.add(button, right - width, width, BUTTON_H);
            right -= width + 8.0;
        }
        self.next(BUTTON_H);
    }

    /// Puts everything into the panel and gives it its size.
    fn fill(self, panel: &SavePanel) -> NSSize {
        let size = NSSize::new(WIDTH, self.y + PAD);
        let content = NSView::initWithFrame(
            NSView::alloc(self.mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), size),
        );
        for (view, mut place) in self.views {
            place.origin.y = size.height - place.origin.y - place.size.height;
            view.setFrame(place);
            content.addSubview(&view);
        }
        panel.setContentSize(size);
        panel.setContentView(Some(&content));
        size
    }
}

/// Shows the window and waits for the answer.
fn run(
    mtm: MainThreadMarker,
    model: Model,
    content: &Content,
    interrupted: Interrupted,
) -> Outcome {
    // What the fields give out goes away with each pool, not at the end.
    autoreleasepool(|_| {
        let app = ensure_app(mtm);
        let panel = SavePanel::new(mtm, model, interrupted);
        let size = panel.build(mtm, content);
        // The wait for the main thread can have been long.
        panel.look();
        if !panel.is_done() {
            panel.start_timer();
            show(&app, mtm, &panel, size);
            match panel.ivars().views.get() {
                Some(Views::Form(v)) => panel.makeFirstResponder(Some(&v.username)),
                Some(Views::Choice(rows)) => rows
                    .first()
                    .is_some_and(|row| row.hit.scrollRectToVisible(row.hit.bounds())),
                _ => false,
            };
        }
        while !panel.is_done() {
            autoreleasepool(|_| {
                let until = NSDate::dateWithTimeIntervalSinceNow(LOOK_SECS);
                let event = app.nextEventMatchingMask_untilDate_inMode_dequeue(
                    NSEventMask::Any,
                    Some(&until),
                    unsafe { NSDefaultRunLoopMode },
                    true,
                );
                panel.look();
                if let Some(event) = event {
                    app.sendEvent(&event);
                }
            });
        }
        let outcome = panel.ivars().outcome.borrow_mut().take();
        outcome.unwrap_or(Err(Closed::Cancelled))
    })
}

/// Runs `f` on the main thread and waits for it. `None` if it didn't run.
///
/// The picker goes through the main dispatch queue. While something from that
/// queue runs, nothing else from it does, and this window may be open for
/// minutes: a notice of a lock that came that way would wait until it closed.
/// So this one goes through the run loop.
fn on_main_loop<T: Send + 'static>(
    f: impl FnOnce(MainThreadMarker) -> T + Send + 'static,
) -> Option<T> {
    if let Some(mtm) = MainThreadMarker::new() {
        return Some(f(mtm));
    }
    let (tx, rx) = mpsc::channel();
    let once = Mutex::new(Some((f, tx)));
    let block = RcBlock::new(move || {
        let taken = once.lock().ok().and_then(|mut once| once.take());
        if let (Some((f, tx)), Some(mtm)) = (taken, MainThreadMarker::new()) {
            let _ = tx.send(f(mtm));
        }
    });
    // SAFETY: the block owns only `Send` values, and runs once, on the main
    // thread. Waking up a run loop is allowed from any thread.
    unsafe {
        NSRunLoop::mainRunLoop().performBlock(&block);
        CFRunLoopWakeUp(CFRunLoopGetMain());
    }
    drop(block);
    rx.recv().ok()
}

/// wardenfill's window for saving a login. The setting for the picker doesn't
/// matter here: AppleScript dialogs can't keep a password safe.
pub struct PanelSaveUi {
    interrupted: Interrupted,
}

impl PanelSaveUi {
    /// `interrupted` says whether the vault was locked, or the Mac slept,
    /// locked its screen or changed the user, since the user asked to save. It
    /// is asked about ten times a second, on the main thread, and must not
    /// become false again.
    pub fn new(interrupted: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self {
            interrupted: Arc::new(interrupted),
        }
    }

    fn ask(&self, mut model: Model, content: Content) -> Outcome {
        // No window at all if it had to close at once.
        if let Some(why) = model.tick(Instant::now(), (self.interrupted)()) {
            return Err(why);
        }
        let interrupted = self.interrupted.clone();
        on_main_loop(move |mtm| run(mtm, model, &content, interrupted))
            .unwrap_or(Err(Closed::Cancelled))
    }
}

impl SaveUi for PanelSaveUi {
    fn form(&self, request: &SaveRequest, until: Instant) -> Result<SaveInput, Closed> {
        let model = Model::Form(SaveModel::new(request.clone(), until));
        match self.ask(model, Content::Form(request.clone()))? {
            Answer::Form(input) => Ok(input),
            _ => Err(Closed::Cancelled),
        }
    }

    fn choose(&self, choice: &SaveChoice, until: Instant) -> Result<SaveTarget, Closed> {
        let model = Model::Choice(QuestionModel::choice(choice, until));
        match self.ask(model, Content::Choice(choice.clone()))? {
            Answer::Choice(target) => Ok(target),
            _ => Err(Closed::Cancelled),
        }
    }

    fn confirm(&self, confirm: &SaveConfirm, until: Instant) -> Result<SaveAnswer, Closed> {
        let model = Model::Confirm(QuestionModel::confirm(confirm, until));
        match self.ask(model, Content::Confirm(confirm.clone()))? {
            Answer::Confirm(answer) => Ok(answer),
            _ => Err(Closed::Cancelled),
        }
    }

    fn interrupted(&self) -> bool {
        (self.interrupted)()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use wardenfill_core::save::{SaveEntry, SaveKind, TIME_LIMIT};
    use NSEventModifierFlags as F;

    use super::*;

    const RETURN: u16 = 36;
    const ENTER: u16 = 76;
    const ESCAPE: u16 = 53;
    const TAB: u16 = 48;
    const LEFT: u16 = 123;
    const RIGHT: u16 = 124;
    const DOWN: u16 = 125;
    const UP: u16 = 126;

    fn press(code: u16, layout: Layout) -> Option<Key> {
        // The arrow keys come with these two.
        question_key(code, F::NumericPad | F::Function, false, layout)
    }

    /// A debug build compares the methods with those of AppKit here.
    #[test]
    fn the_panel_class_fits_appkit() {
        use objc2::ClassType;
        let class = SavePanel::class();
        for method in [
            sel!(look:),
            sel!(goOn:),
            sel!(giveUp:),
            sel!(answerClicked:),
            sel!(generateClicked:),
            sel!(typeClicked:),
            sel!(symbolsClicked:),
            sel!(comboBoxWillPopUp:),
            sel!(control:textView:doCommandBySelector:),
        ] {
            assert!(class.instance_method(method).is_some(), "{method:?}");
        }
    }

    #[test]
    fn keys_of_a_question() {
        for layout in [Layout::Rows, Layout::Buttons] {
            assert_eq!(press(RETURN, layout), Some(Key::Return));
            assert_eq!(press(ENTER, layout), Some(Key::Return));
            assert_eq!(press(ESCAPE, layout), Some(Key::Escape));
            assert_eq!(press(TAB, layout), Some(Key::Next));
            let back = question_key(TAB, F::Shift, false, layout);
            assert_eq!(back, Some(Key::Previous));
            // Space, a letter.
            assert_eq!(press(49, layout), None);
            assert_eq!(press(0, layout), None);
        }
        assert_eq!(press(DOWN, Layout::Rows), Some(Key::Next));
        assert_eq!(press(UP, Layout::Rows), Some(Key::Previous));
        assert_eq!(press(LEFT, Layout::Rows), None);
        assert_eq!(press(RIGHT, Layout::Rows), None);
        // From right to left, Cancel at the right end.
        assert_eq!(press(LEFT, Layout::Buttons), Some(Key::Next));
        assert_eq!(press(RIGHT, Layout::Buttons), Some(Key::Previous));
        assert_eq!(press(DOWN, Layout::Buttons), None);
        assert_eq!(press(UP, Layout::Buttons), None);
    }

    #[test]
    fn a_held_or_modified_return_answers_no_question() {
        let none = F::empty();
        for layout in [Layout::Rows, Layout::Buttons] {
            assert_eq!(question_key(RETURN, none, true, layout), None);
            assert_eq!(question_key(ENTER, none, true, layout), None);
            // An arrow or Tab can be held.
            assert_eq!(question_key(TAB, none, true, layout), Some(Key::Next));
            for flags in [F::Command, F::Option, F::Control, F::Command | F::Shift] {
                assert_eq!(question_key(RETURN, flags, false, layout), None);
            }
            let caps = question_key(RETURN, F::CapsLock, false, layout);
            assert_eq!(caps, Some(Key::Return));
        }
    }

    #[test]
    fn keys_of_the_form() {
        assert_eq!(form_key(sel!(insertNewline:), false), Some(Key::Return));
        assert_eq!(form_key(sel!(cancelOperation:), false), Some(Key::Escape));
        // Tab and the arrows stay with the fields.
        for command in [sel!(insertTab:), sel!(moveDown:), sel!(moveUp:)] {
            assert_eq!(form_key(command, false), None);
        }
        // In the open list, Return takes a username and Escape closes the list.
        assert_eq!(form_key(sel!(insertNewline:), true), None);
        assert_eq!(form_key(sel!(cancelOperation:), true), None);
    }

    #[test]
    fn edit_shortcuts_reach_the_field() {
        for (key, action) in [
            ("v", sel!(paste:)),
            ("x", sel!(cut:)),
            ("c", sel!(copy:)),
            ("a", sel!(selectAll:)),
        ] {
            assert_eq!(edit_action(key, F::Command, false), Some(action));
            let caps = edit_action(&key.to_uppercase(), F::Command | F::CapsLock, false);
            assert_eq!(caps, Some(action));
            for flags in [
                F::empty(),
                F::Shift,
                F::Command | F::Shift,
                F::Command | F::Option,
                F::Command | F::Control,
            ] {
                assert_eq!(edit_action(key, flags, false), None, "{key}");
            }
        }
        for key in ["", "1", "2", "q", "w", "\r"] {
            assert_eq!(edit_action(key, F::Command, false), None, "{key:?}");
        }
    }

    #[test]
    fn nothing_is_copied_out_of_the_password_field() {
        assert_eq!(edit_action("v", F::Command, true), Some(sel!(paste:)));
        assert_eq!(edit_action("a", F::Command, true), Some(sel!(selectAll:)));
        assert_eq!(edit_action("c", F::Command, true), None);
        assert_eq!(edit_action("x", F::Command, true), None);
    }

    /// How each of the three windows closes. None of them can open here.
    fn all_close(ui: &PanelSaveUi, until: Instant) -> [Option<Closed>; 3] {
        let (host, username) = ("shop.example.com".to_owned(), Some("alice".to_owned()));
        let request = SaveRequest::new(host.clone(), Vec::new(), [], None);
        let choice = SaveChoice {
            host: host.clone(),
            username: username.clone(),
            entries: vec![SaveEntry {
                id: "a".into(),
                name: "Shop".into(),
                folder: None,
            }],
        };
        let confirm = SaveConfirm {
            host,
            username,
            kind: SaveKind::New,
        };
        [
            ui.form(&request, until).err(),
            ui.choose(&choice, until).err(),
            ui.confirm(&confirm, until).err(),
        ]
    }

    #[test]
    fn no_window_opens_after_an_interrupt_or_when_the_time_is_over() {
        let now = Instant::now();
        let locked = PanelSaveUi::new(|| true);
        assert!(locked.interrupted());
        assert_eq!(
            all_close(&locked, now + TIME_LIMIT),
            [Some(Closed::Interrupted); 3]
        );

        let late = PanelSaveUi::new(|| false);
        assert!(!late.interrupted());
        let over = now.checked_sub(Duration::from_millis(1)).unwrap_or(now);
        assert_eq!(all_close(&late, over), [Some(Closed::TimedOut); 3]);
    }

    #[test]
    fn keys_go_to_the_model_of_the_open_window() {
        let until = Instant::now() + TIME_LIMIT;
        let mut form = SaveModel::new(
            SaveRequest::new("shop.example.com".into(), Vec::new(), [], None),
            until,
        );
        form.set_password(Zeroizing::new("wfsecret-panel".into()));
        let outcome = Model::Form(form).key(Key::Return);
        assert!(matches!(outcome, Some(Ok(Answer::Form(_)))));

        let confirm = SaveConfirm {
            host: "shop.example.com".into(),
            username: None,
            kind: SaveKind::New,
        };
        let open = || Model::Confirm(QuestionModel::confirm(&confirm, until));
        let key = press(RETURN, Layout::Buttons).unwrap();
        assert!(matches!(open().key(key), Some(Err(Closed::Cancelled))));
        let mut m = open();
        assert!(m.key(press(LEFT, Layout::Buttons).unwrap()).is_none());
        assert!(matches!(
            m.key(key),
            Some(Ok(Answer::Confirm(SaveAnswer::New)))
        ));
        let closed = open().tick(Instant::now(), true);
        assert_eq!(closed, Some(Closed::Interrupted));
    }
}
