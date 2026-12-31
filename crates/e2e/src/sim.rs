//! A simulated browser, picker and vault recorder for engine acceptance tests.
//!
//! The simulated browser keeps form fields with values. Typing goes into the
//! focused field, Tab moves to the next field, and every keystroke is logged
//! with the app it went to, so tests can assert exactly what reached where.
//! Time is virtual: `sleep` advances the clock without waiting, unless a test
//! sets `real_pauses`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use wardenfill_core::card::{CardSecret, FieldHints};
use wardenfill_core::context::Browser;
use wardenfill_core::matching::LoginMeta;
use wardenfill_core::platform::{
    AppId, CardPickerRequest, FieldContent, FieldKind, FocusedElement, FocusedField, Picker,
    PickerChoice, PickerRequest, Platform, ScriptUrl, Signer,
};
use wardenfill_core::save::{
    Closed, PasswordWay, SaveAnswer, SaveChoice, SaveConfirm, SaveInput, SaveKind, SaveRequest,
    SaveTarget, SaveUi,
};
use wardenfill_core::save_model::{Key, QuestionModel, SaveModel};
use wardenfill_core::vault::{LoginSecret, Vault, VaultError, VaultIndex, VaultStatus};
use zeroize::Zeroizing;

pub const ORION: &str = "com.kagi.kagimacOS";
/// A Unix time at the start of a 30-second TOTP period.
const PERIOD_START: u64 = 1_765_999_980;

/// An engine for tests: no typing delays, and every built-in browser and
/// app already trusted with the simulated signer (signer checks have their
/// own tests).
pub fn test_engine() -> wardenfill_core::engine::Engine {
    let mut e = wardenfill_core::engine::Engine::new(wardenfill_core::settings::Settings {
        key_delay_ms: 0,
        focus_settle_ms: 0,
        ..Default::default()
    });
    for b in wardenfill_core::apps::BROWSERS {
        for id in b.bundle_ids {
            e.pin_signer(id, "team:SIMTEAM");
        }
    }
    for a in wardenfill_core::apps::known_apps() {
        for id in &a.bundle_ids {
            e.pin_signer(id, "team:SIMTEAM");
        }
    }
    e
}

pub fn orion() -> AppId {
    AppId {
        bundle_id: ORION.into(),
        pid: 4242,
        name: "Orion".into(),
    }
}

pub fn other_app(name: &str) -> AppId {
    AppId {
        bundle_id: format!("com.example.{}", name.to_lowercase()),
        pid: 777,
        name: name.into(),
    }
}

#[derive(Debug, Clone)]
pub struct SimField {
    pub name: String,
    pub kind: FieldKind,
    pub value: String,
    /// What the page showed in it from the start.
    pub initial: String,
    pub otp: bool,
    /// What the page says about the field, for recognising card fields.
    pub hints: FieldHints,
    pub dropdown: bool,
    /// The field's own frame, inside the page or the page's `frame_url`.
    pub frame_url: Option<String>,
    /// Puts a space after every four characters while typing.
    pub formats: bool,
    /// Accessibility doesn't show this field when it has the focus.
    pub unreadable: bool,
    /// Tab doesn't get out of this field.
    pub keeps_tab: bool,
    moves_on: Option<MovesOn>,
    /// Characters typed into it.
    typed: usize,
}

/// A page script that puts the focus into the next field.
#[derive(Debug, Clone, Copy)]
struct MovesOn {
    after_chars: usize,
    delay: Duration,
    /// Until then nothing has the focus.
    through_nothing: bool,
}

impl SimField {
    fn new(name: &str, kind: FieldKind) -> Self {
        Self {
            name: name.into(),
            kind,
            value: String::new(),
            initial: String::new(),
            otp: false,
            hints: FieldHints::default(),
            dropdown: false,
            frame_url: None,
            formats: false,
            unreadable: false,
            keeps_tab: false,
            moves_on: None,
            typed: 0,
        }
    }
    pub fn text(name: &str) -> Self {
        Self::new(name, FieldKind::Text)
    }
    pub fn password(name: &str) -> Self {
        Self::new(name, FieldKind::Secure)
    }
    pub fn otp(name: &str) -> Self {
        Self {
            otp: true,
            ..Self::text(name)
        }
    }
    pub fn button(name: &str) -> Self {
        Self::new(name, FieldKind::Other)
    }
    /// A field to choose a value from.
    pub fn select(name: &str) -> Self {
        Self {
            dropdown: true,
            ..Self::button(name)
        }
    }
    pub fn with_hints(mut self, hints: FieldHints) -> Self {
        self.hints = hints;
        self
    }
    /// The page shows this text in the field already.
    pub fn with_value(mut self, value: &str) -> Self {
        self.value = value.into();
        self.initial = value.into();
        self
    }
    /// Puts the field into a frame of its own.
    pub fn framed(mut self, url: &str) -> Self {
        self.frame_url = Some(url.into());
        self
    }
    pub fn formatting(mut self) -> Self {
        self.formats = true;
        self
    }
    pub fn unreadable(mut self) -> Self {
        self.unreadable = true;
        self
    }
    pub fn keeping_tab(mut self) -> Self {
        self.keeps_tab = true;
        self
    }
    /// The page moves the focus to the next field this long after so many
    /// characters are in.
    pub fn moving_on(mut self, after_chars: usize, delay: Duration) -> Self {
        self.moves_on = Some(MovesOn {
            after_chars,
            delay,
            through_nothing: false,
        });
        self
    }
    /// Like `moving_on`, and until then nothing has the focus.
    pub fn moving_on_through_nothing(self, after_chars: usize, delay: Duration) -> Self {
        let mut field = self.moving_on(after_chars, delay);
        if let Some(m) = &mut field.moves_on {
            m.through_nothing = true;
        }
        field
    }

    /// One key arrives.
    fn receive(&mut self, c: char) {
        self.typed += 1;
        if self.kind == FieldKind::Other {
            return;
        }
        let shown = self.value.chars().filter(|c| *c != ' ').count();
        if self.formats && shown > 0 && shown % 4 == 0 {
            self.value.push(' ');
        }
        self.value.push(c);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptMode {
    /// AppleScript reports the top-level page URL.
    SameAsPage,
    Url(String),
    Denied,
    Unavailable,
}

#[derive(Debug, Clone)]
pub struct SimPage {
    /// Top-level page URL.
    pub url: String,
    /// URL of the frame holding the fields, if they're in an iframe.
    pub frame_url: Option<String>,
    /// Frames between that one and the page, innermost first. `None` hides
    /// its address.
    pub frames_between: Vec<Option<String>>,
    pub fields: Vec<SimField>,
    pub focus: Option<usize>,
    /// Focus is in the address bar, not the page.
    pub focus_in_chrome: bool,
    /// Tab after the last field goes to the address bar. Otherwise nothing
    /// has the focus then.
    pub tab_leaves_page: bool,
    /// The fields are an app's own (no web area around them).
    pub native: bool,
    /// Generation, so fields on a new page get new element tokens.
    generation: u64,
}

impl SimPage {
    pub fn new(url: &str, fields: Vec<SimField>, focus: usize) -> Self {
        Self {
            url: url.into(),
            frame_url: None,
            frames_between: Vec::new(),
            fields,
            focus: Some(focus),
            focus_in_chrome: false,
            tab_leaves_page: false,
            native: false,
            generation: 0,
        }
    }

    /// The usual login form: username, password, submit button.
    pub fn login(url: &str, focus: usize) -> Self {
        Self::new(
            url,
            vec![
                SimField::text("username"),
                SimField::password("password"),
                SimField::button("submit"),
            ],
            focus,
        )
    }

    /// An app's own login form (no web content): username, password, button.
    pub fn native_login(focus: usize) -> Self {
        let mut p = Self::login("about:blank", focus);
        p.native = true;
        p
    }

    pub fn in_frame(mut self, frame_url: &str) -> Self {
        self.frame_url = Some(frame_url.into());
        self
    }

    pub fn leaving_to_address_bar(mut self) -> Self {
        self.tab_leaves_page = true;
        self
    }

    /// Puts another frame around the ones there are, inside the page.
    pub fn with_frame_between(mut self, url: Option<&str>) -> Self {
        self.frames_between.push(url.map(Into::into));
        self
    }

    pub fn value(&self, name: &str) -> &str {
        &self
            .fields
            .iter()
            .find(|f| f.name == name)
            .expect("field")
            .value
    }
}

#[derive(Debug, Clone)]
pub struct Submission {
    pub url: String,
    pub values: Vec<(String, String)>,
}

/// Something that happens to the simulated browser.
type Change = Box<dyn FnOnce(&mut SimState)>;

pub struct SimState {
    pub app: Option<AppId>,
    /// The app that shows the page or fields (the frontmost app can change).
    pub page_app: AppId,
    /// Who signed `page_app`.
    pub signer: Signer,
    pub accessibility: bool,
    /// macOS version, which decides where the permission is.
    pub macos: (isize, isize),
    /// macOS keeps the page from us, although we have the permission.
    pub reads_refused: bool,
    /// The browser just started: it shows its focused element only this long
    /// after the first question.
    pub wakes_after: Option<Duration>,
    asked_at: Cell<Option<Duration>>,
    pub ax_url_available: bool,
    /// Accessibility shows the address of the top-level page.
    pub tab_url_available: bool,
    /// The way up from the field ends at the window.
    pub reaches_window: bool,
    /// Which tab the page is in.
    pub tab_token: u64,
    /// Tab jumps over buttons and dropdowns, as in Safari.
    pub tab_only_to_text: bool,
    /// How long the focus takes to arrive after Tab.
    pub tab_takes: Duration,
    /// The browser says whether a field has text in it.
    pub content_available: bool,
    /// Calls of `focused_field`, which on a Mac can ask for what is in the
    /// field.
    pub content_reads: usize,
    pub script: ScriptMode,
    pub page: SimPage,
    pub window_token: u64,
    /// Everything typed: (bundle id it went to, text).
    pub typed: Vec<(String, String)>,
    pub chars_typed: usize,
    pub tabs: usize,
    pub returns: usize,
    pub submissions: Vec<Submission>,
    pub clipboard: Option<(String, Duration)>,
    pub notices: Vec<String>,
    /// After this many characters, a page script moves focus (FILL-020).
    pub steal_focus_after: Option<usize>,
    /// After this many characters, the user switches app (FILL-021).
    pub switch_app_after: Option<usize>,
    /// After this many characters, anything else happens.
    then_after: Option<(usize, Change)>,
    /// How far the wall clock is ahead of `now`, which stands still while a
    /// Mac sleeps. Negative after somebody set the clock back.
    pub wall_clock_ahead: i64,
    /// A page script will put the focus into this field at this time.
    focus_later: Option<(Duration, usize)>,
    /// Pauses take as long as they say. For runs with a real vault client,
    /// which does things by itself in the meantime.
    pub real_pauses: bool,
    start: Instant,
    elapsed: Duration,
    unix_start: u64,
}

pub struct SimBrowser {
    pub state: RefCell<SimState>,
}

impl SimState {
    fn pass_time(&mut self, d: Duration) {
        self.elapsed += d;
        if let Some((at, field)) = self.focus_later {
            if self.elapsed >= at {
                self.focus_later = None;
                self.page.focus = Some(field);
            }
        }
    }

    /// One key goes to the focused field, and the page's script sees it.
    fn receive(&mut self, c: char) {
        let Some(i) = self.page.focus else { return };
        let field = &mut self.page.fields[i];
        field.receive(c);
        let Some(m) = field.moves_on.filter(|m| m.after_chars == field.typed) else {
            return;
        };
        if m.delay.is_zero() {
            self.page.focus = Some(i + 1);
            return;
        }
        self.focus_later = Some((self.elapsed + m.delay, i + 1));
        if m.through_nothing {
            self.page.focus = None;
        }
    }
}

impl SimBrowser {
    pub fn new(page: SimPage) -> Self {
        Self {
            state: RefCell::new(SimState {
                app: Some(orion()),
                page_app: orion(),
                signer: Signer::Team("SIMTEAM".into()),
                accessibility: true,
                macos: (26, 0),
                reads_refused: false,
                wakes_after: None,
                asked_at: Default::default(),
                ax_url_available: true,
                tab_url_available: true,
                reaches_window: true,
                tab_token: 1,
                tab_only_to_text: false,
                tab_takes: Duration::ZERO,
                content_available: true,
                content_reads: 0,
                script: ScriptMode::SameAsPage,
                page,
                window_token: 1,
                typed: Vec::new(),
                chars_typed: 0,
                tabs: 0,
                returns: 0,
                submissions: Vec::new(),
                clipboard: None,
                notices: Vec::new(),
                steal_focus_after: None,
                switch_app_after: None,
                then_after: None,
                wall_clock_ahead: 0,
                focus_later: None,
                real_pauses: false,
                start: Instant::now(),
                elapsed: Duration::ZERO,
                unix_start: PERIOD_START + 10, // 10 s into a TOTP period
            }),
        }
    }

    /// Puts another browser or app in front, showing this page.
    pub fn with_app(self, bundle_id: &str, name: &str) -> Self {
        {
            let mut s = self.state.borrow_mut();
            let app = AppId {
                bundle_id: bundle_id.into(),
                pid: 5000,
                name: name.into(),
            };
            s.page_app = app.clone();
            s.app = Some(app);
        }
        self
    }

    /// Navigates to a new page (new element tokens).
    pub fn navigate(&self, mut page: SimPage) {
        let mut s = self.state.borrow_mut();
        page.generation = s.page.generation + 1;
        s.focus_later = None;
        s.page = page;
    }

    /// The user clicks submit: the "fixture server" records the form values.
    pub fn submit(&self) -> Submission {
        let mut s = self.state.borrow_mut();
        let sub = Submission {
            url: s.page.url.clone(),
            values: s
                .page
                .fields
                .iter()
                .filter(|f| f.kind != FieldKind::Other)
                .map(|f| (f.name.clone(), f.value.clone()))
                .collect(),
        };
        s.submissions.push(sub.clone());
        sub
    }

    pub fn value(&self, name: &str) -> String {
        self.state.borrow().page.value(name).to_string()
    }

    pub fn typed_total(&self) -> String {
        self.state
            .borrow()
            .typed
            .iter()
            .map(|(_, t)| t.as_str())
            .collect()
    }

    pub fn typed_into(&self, bundle_id: &str) -> String {
        self.state
            .borrow()
            .typed
            .iter()
            .filter(|(b, _)| b == bundle_id)
            .map(|(_, t)| t.as_str())
            .collect()
    }

    pub fn advance(&self, d: Duration) {
        self.state.borrow_mut().pass_time(d);
    }

    /// The Mac sleeps: only the wall clock runs on.
    pub fn asleep(&self, d: Duration) {
        self.state.borrow_mut().wall_clock_ahead += d.as_secs() as i64;
    }

    /// Changes something once this many more characters are typed.
    pub fn after_chars(&self, n: usize, change: impl FnOnce(&mut SimState) + 'static) {
        let mut s = self.state.borrow_mut();
        s.then_after = Some((s.chars_typed + n, Box::new(change)));
    }

    pub fn set_unix_offset(&self, secs_into_period: u64) {
        let mut s = self.state.borrow_mut();
        s.unix_start = PERIOD_START + secs_into_period;
        s.elapsed = Duration::ZERO;
    }

    pub fn with<R>(&self, f: impl FnOnce(&mut SimState) -> R) -> R {
        f(&mut self.state.borrow_mut())
    }

    /// The focused field, for `focused_field` and `password_field`.
    fn field(&self) -> Option<FocusedField> {
        let focus = self.focused_element()?;
        let s = self.state.borrow();
        // Another app or the browser's own address bar: not one of the fields.
        let field = s
            .page
            .focus
            .filter(|_| focus.in_web_content)
            .map(|i| &s.page.fields[i]);
        Some(FocusedField {
            focus,
            hints: field.map(|f| f.hints.clone()).unwrap_or_default(),
            content: match field {
                Some(f) if s.content_available && f.value.is_empty() => FieldContent::Empty,
                Some(_) if s.content_available => FieldContent::HasText,
                _ => FieldContent::Unknown,
            },
        })
    }
}

impl Platform for SimBrowser {
    fn accessibility_trusted(&self) -> bool {
        self.state.borrow().accessibility
    }

    fn permission_setting(&self) -> &'static str {
        let (major, minor) = self.state.borrow().macos;
        wardenfill_core::platform::permission_setting(major, minor)
    }

    fn focus_read_refused(&self) -> bool {
        self.state.borrow().reads_refused
    }

    fn frontmost_app(&self) -> Option<AppId> {
        self.state.borrow().app.clone()
    }

    fn focused_element(&self) -> Option<FocusedElement> {
        let s = self.state.borrow();
        let app = s.app.as_ref()?;
        if s.reads_refused {
            return None;
        }
        if let Some(wait) = s.wakes_after {
            let asked = s.asked_at.get().unwrap_or(s.elapsed);
            s.asked_at.set(Some(asked));
            if s.elapsed - asked < wait {
                return None;
            }
        }
        if app.bundle_id != s.page_app.bundle_id {
            return Some(FocusedElement {
                token: 9_000,
                window_token: 900,
                kind: FieldKind::Text,
                in_web_content: false,
                document_url: None,
                top_document_url: None,
                looks_like_otp: false,
                web_area_urls: Vec::new(),
                reached_window: true,
                page_token: None,
                dropdown: false,
            });
        }
        let idx = s.page.focus?;
        let field = &s.page.fields[idx];
        if field.unreadable && !s.page.focus_in_chrome {
            return None;
        }
        let frames = [&field.frame_url, &s.page.frame_url];
        let frame_url = frames.into_iter().flatten().next();
        let doc = frame_url.unwrap_or(&s.page.url).clone();
        let top = (s.ax_url_available && s.tab_url_available).then(|| s.page.url.clone());
        let in_web_content = !s.page.focus_in_chrome && !s.page.native;
        let mut web_area_urls = Vec::new();
        if in_web_content {
            for frame in frames.into_iter().flatten() {
                web_area_urls.push(s.ax_url_available.then(|| frame.clone()));
            }
            web_area_urls.extend(s.page.frames_between.iter().cloned());
            web_area_urls.push(top.clone());
        }
        // A field on the page itself has the page's address.
        let doc_available = s.ax_url_available && (s.tab_url_available || frame_url.is_some());
        Some(FocusedElement {
            token: if s.page.focus_in_chrome {
                8_000_000
            } else {
                s.page.generation * 1000 + idx as u64 + 1
            },
            window_token: s.window_token,
            kind: if s.page.focus_in_chrome {
                FieldKind::Text
            } else {
                field.kind
            },
            in_web_content,
            document_url: (doc_available && !s.page.native).then_some(doc),
            top_document_url: top.filter(|_| !s.page.native),
            looks_like_otp: field.otp,
            web_area_urls,
            reached_window: s.reaches_window,
            page_token: in_web_content.then_some(s.tab_token * 1000 + s.page.generation),
            dropdown: in_web_content && field.dropdown,
        })
    }

    fn focused_field(&self) -> Option<FocusedField> {
        self.with(|s| s.content_reads += 1);
        self.field()
    }

    fn password_field(&self) -> Option<FocusedField> {
        self.field()
    }

    fn script_tab_url(&self, _browser: &Browser) -> ScriptUrl {
        let s = self.state.borrow();
        match &s.script {
            ScriptMode::SameAsPage => ScriptUrl::Url(s.page.url.clone()),
            ScriptMode::Url(u) => ScriptUrl::Url(u.clone()),
            ScriptMode::Denied => ScriptUrl::PermissionDenied,
            ScriptMode::Unavailable => ScriptUrl::Unavailable("no window".into()),
        }
    }

    fn app_signer(&self, app: &AppId) -> Signer {
        let s = self.state.borrow();
        if app.bundle_id == s.page_app.bundle_id {
            s.signer.clone()
        } else {
            Signer::Team("OTHERTEAM".into())
        }
    }

    fn type_text(&self, text: &str) {
        let mut s = self.state.borrow_mut();
        let target = s
            .app
            .as_ref()
            .map(|a| a.bundle_id.clone())
            .unwrap_or_default();
        s.typed.push((target.clone(), text.to_string()));
        if target == s.page_app.bundle_id && !s.page.focus_in_chrome {
            text.chars().for_each(|c| s.receive(c));
        }
        s.chars_typed += text.chars().count();
        if s.steal_focus_after.is_some_and(|n| s.chars_typed >= n) {
            s.steal_focus_after = None;
            // A page script focuses the last text field (a search box, say).
            let n = s.page.fields.len();
            s.page.fields.push(SimField::text("search"));
            s.page.focus = Some(n);
        }
        if s.switch_app_after.is_some_and(|n| s.chars_typed >= n) {
            s.switch_app_after = None;
            s.app = Some(other_app("Messages"));
        }
        if s.then_after
            .as_ref()
            .is_some_and(|(n, _)| s.chars_typed >= *n)
        {
            let (_, change) = s.then_after.take().expect("checked above");
            change(&mut s);
        }
    }

    fn press_tab(&self) {
        let mut s = self.state.borrow_mut();
        s.tabs += 1;
        let Some(from) = s.page.focus else { return };
        if s.page.fields[from].keeps_tab {
            return;
        }
        let next = (from + 1..s.page.fields.len())
            .find(|i| !s.tab_only_to_text || s.page.fields[*i].kind != FieldKind::Other);
        if next.is_none() && s.page.tab_leaves_page {
            s.page.focus_in_chrome = true;
        } else if let (false, Some(next)) = (s.tab_takes.is_zero(), next) {
            s.focus_later = Some((s.elapsed + s.tab_takes, next));
        } else {
            s.page.focus = next;
        }
    }

    fn press_return(&self) {
        self.state.borrow_mut().returns += 1;
        self.submit();
    }

    fn set_clipboard_concealed(&self, text: &str, clear_after: Duration) {
        self.state.borrow_mut().clipboard = Some((text.to_string(), clear_after));
    }

    fn notify(&self, message: &str) {
        self.state.borrow_mut().notices.push(message.to_string());
    }

    fn now(&self) -> Instant {
        let s = self.state.borrow();
        s.start + s.elapsed
    }

    fn sleep(&self, d: Duration) {
        if self.with(|s| s.real_pauses) {
            std::thread::sleep(d);
        }
        self.state.borrow_mut().pass_time(d);
    }

    fn unix_time(&self) -> u64 {
        let s = self.state.borrow();
        (s.unix_start + s.elapsed.as_secs()).saturating_add_signed(s.wall_clock_ahead)
    }
}

/// A scripted picker that records what it was shown.
pub struct SimPicker {
    choose: Box<dyn Fn(&PickerRequest) -> PickerChoice>,
    /// The card to pick, if the picker lists it.
    card: Option<String>,
    pub confirm_answer: bool,
    pub requests: RefCell<Vec<PickerRequest>>,
    pub card_requests: RefCell<Vec<CardPickerRequest>>,
    pub confirms: RefCell<Vec<String>>,
}

impl SimPicker {
    pub fn new(choose: impl Fn(&PickerRequest) -> PickerChoice + 'static) -> Self {
        Self {
            choose: Box::new(choose),
            card: None,
            confirm_answer: false,
            requests: RefCell::default(),
            card_requests: RefCell::default(),
            confirms: RefCell::default(),
        }
    }

    /// Presses Return on the preselected row. A list of cards has none, so
    /// there it picks nothing.
    pub fn preselected() -> Self {
        Self::new(|r| match r.preselect {
            Some(i) => PickerChoice::Item {
                id: r.items[i].id.clone(),
                action: wardenfill_core::platform::PickerAction::Fill,
            },
            None => PickerChoice::Cancelled,
        })
    }

    /// Picks the item with this id (searching all logins if needed), or the
    /// card with this id if the list has it.
    pub fn pick_id(id: &str) -> Self {
        let login = id.to_string();
        let mut p = Self::new(move |_| PickerChoice::Item {
            id: login.clone(),
            action: wardenfill_core::platform::PickerAction::Fill,
        });
        p.card = Some(id.to_string());
        p
    }

    pub fn escape() -> Self {
        Self::new(|_| PickerChoice::Cancelled)
    }

    pub fn confirming(mut self, yes: bool) -> Self {
        self.confirm_answer = yes;
        self
    }

    pub fn last_request(&self) -> PickerRequest {
        self.requests
            .borrow()
            .last()
            .cloned()
            .expect("picker was not shown")
    }

    /// How often it listed logins.
    pub fn shown(&self) -> usize {
        self.requests.borrow().len()
    }

    pub fn last_card_request(&self) -> CardPickerRequest {
        self.card_requests
            .borrow()
            .last()
            .cloned()
            .expect("card picker was not shown")
    }

    /// How often it listed cards.
    pub fn cards_shown(&self) -> usize {
        self.card_requests.borrow().len()
    }
}

impl Picker for SimPicker {
    fn pick(&self, request: &PickerRequest) -> PickerChoice {
        self.requests.borrow_mut().push(request.clone());
        (self.choose)(request)
    }

    fn pick_card(&self, request: &CardPickerRequest) -> Option<String> {
        self.card_requests.borrow_mut().push(request.clone());
        let id = self.card.as_ref()?;
        request
            .cards
            .iter()
            .any(|c| c.id == *id)
            .then(|| id.clone())
    }

    fn confirm(&self, message: &str) -> bool {
        self.confirms.borrow_mut().push(message.to_string());
        self.confirm_answer
    }
}

/// The windows for saving a login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    /// The confirm of a site that only one source could read.
    Site,
    Form,
    Choice,
    Confirm,
}

/// What the user does in a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Key(Key),
    /// The button of a confirm with this answer, if there is one.
    Button(SaveAnswer),
}

/// A scripted user in front of the windows for saving a login. The windows
/// are the real models, with the simulated browser's clock. One that gets no
/// answer stays open until its time is over.
pub struct SimSaveUi<'a> {
    browser: &'a SimBrowser,
    username: String,
    /// `None`: the user generates one.
    password: Option<String>,
    /// Leaves the choice between typing and generating as it is.
    keep_way: bool,
    presses: Vec<(Window, Vec<Press>)>,
    while_open: Option<Box<dyn Fn(Window) + 'a>>,
    /// Lock, sleep and so on. Shared, so that anything can set it.
    pub interrupted: Rc<Cell<bool>>,
    /// Every window that opened.
    pub windows: RefCell<Vec<Window>>,
    pub requests: RefCell<Vec<SaveRequest>>,
    pub choices: RefCell<Vec<SaveChoice>>,
    pub confirms: RefCell<Vec<SaveConfirm>>,
    /// The confirms that the user agreed to.
    pub agreed: RefCell<Vec<(SaveConfirm, SaveAnswer)>>,
}

impl<'a> SimSaveUi<'a> {
    /// Types username and password, and agrees to the first offer.
    pub fn typing(browser: &'a SimBrowser, username: &str, password: &str) -> Self {
        Self {
            browser,
            username: username.into(),
            password: Some(password.into()),
            keep_way: false,
            presses: vec![
                (Window::Site, vec![Press::Button(SaveAnswer::Continue)]),
                (Window::Form, vec![Press::Key(Key::Return)]),
                // The first button after Cancel.
                (Window::Confirm, vec![Press::Key(Key::Click(1))]),
            ],
            while_open: None,
            interrupted: Rc::default(),
            windows: RefCell::default(),
            requests: RefCell::default(),
            choices: RefCell::default(),
            confirms: RefCell::default(),
            agreed: RefCell::default(),
        }
    }

    /// The same with a password that wardenfill makes.
    pub fn generating(browser: &'a SimBrowser, username: &str) -> Self {
        let mut ui = Self::typing(browser, username, "");
        ui.password = None;
        ui
    }

    /// Takes the way that the form has selected. The text is typed in any
    /// case.
    pub fn keeping_way(mut self) -> Self {
        self.keep_way = true;
        self
    }

    /// What the user does in this window instead.
    pub fn pressing(mut self, window: Window, presses: &[Press]) -> Self {
        self.presses.retain(|(w, _)| *w != window);
        self.presses.push((window, presses.to_vec()));
        self
    }

    /// Something that happens while a window is open, before the user
    /// answers.
    pub fn while_open(mut self, run: impl Fn(Window) + 'a) -> Self {
        self.while_open = Some(Box::new(run));
        self
    }

    pub fn username(&self) -> Option<&str> {
        Some(self.username.trim()).filter(|name| !name.is_empty())
    }

    pub fn generates(&self) -> bool {
        self.password.is_none()
    }

    pub fn windows(&self) -> Vec<Window> {
        self.windows.borrow().clone()
    }

    pub fn last_confirm(&self) -> SaveConfirm {
        let confirms = self.confirms.borrow();
        confirms.last().cloned().expect("no confirm was shown")
    }

    fn open(&self, window: Window) {
        self.windows.borrow_mut().push(window);
        if let Some(run) = &self.while_open {
            run(window);
        }
    }

    fn presses(&self, window: Window) -> Vec<Press> {
        self.presses
            .iter()
            .filter(|(w, _)| *w == window)
            .flat_map(|(_, presses)| presses.clone())
            .collect()
    }

    /// Lets the time pass that is left.
    fn leave_open(&self, until: Instant) {
        self.browser
            .advance(until.saturating_duration_since(self.browser.now()));
    }

    fn answer<T: Clone>(
        &self,
        window: Window,
        mut model: QuestionModel<T>,
        button: impl Fn(SaveAnswer) -> Option<usize>,
        until: Instant,
    ) -> Result<T, Closed> {
        self.open(window);
        if let Some(why) = model.tick(self.browser.now(), self.interrupted.get()) {
            return Err(why);
        }
        for press in self.presses(window) {
            let key = match press {
                Press::Key(key) => key,
                Press::Button(answer) => Key::Click(button(answer).expect("no such button")),
            };
            if let Some(answer) = model.key(key) {
                return answer;
            }
        }
        self.leave_open(until);
        let why = model.tick(self.browser.now(), self.interrupted.get());
        Err(why.expect("the window closes when its time is over"))
    }
}

impl SaveUi for SimSaveUi<'_> {
    fn form(&self, request: &SaveRequest, until: Instant) -> Result<SaveInput, Closed> {
        self.requests.borrow_mut().push(request.clone());
        let mut model = SaveModel::new(request.clone(), until);
        self.open(Window::Form);
        if let Some(why) = model.tick(self.browser.now(), self.interrupted.get()) {
            return Err(why);
        }
        model.set_username(&self.username);
        if !self.keep_way {
            model.set_way(match self.password {
                Some(_) => PasswordWay::Type,
                None => PasswordWay::Generate,
            });
        }
        let password = self.password.clone().unwrap_or_default();
        model.set_password(Zeroizing::new(password));
        for press in self.presses(Window::Form) {
            let Press::Key(key) = press else {
                panic!("the form has no buttons with an answer");
            };
            if let Some(input) = model.key(key) {
                return input;
            }
        }
        self.leave_open(until);
        let why = model.tick(self.browser.now(), self.interrupted.get());
        Err(why.expect("the form closes when its time is over"))
    }

    fn choose(&self, choice: &SaveChoice, until: Instant) -> Result<SaveTarget, Closed> {
        self.choices.borrow_mut().push(choice.clone());
        let model = QuestionModel::choice(choice, until);
        self.answer(Window::Choice, model, |_| None, until)
    }

    fn confirm(&self, confirm: &SaveConfirm, until: Instant) -> Result<SaveAnswer, Closed> {
        self.confirms.borrow_mut().push(confirm.clone());
        let window = match confirm.kind {
            SaveKind::Site => Window::Site,
            _ => Window::Confirm,
        };
        let buttons = confirm.buttons();
        let button = |answer| buttons.iter().position(|b| b.answer == Some(answer));
        let model = QuestionModel::confirm(confirm, until);
        let answer = self.answer(window, model, button, until)?;
        self.agreed.borrow_mut().push((confirm.clone(), answer));
        Ok(answer)
    }

    fn interrupted(&self) -> bool {
        self.interrupted.get()
    }
}

/// Wraps a vault and records every call (and runs a hook during unlock).
pub struct RecordingVault<V: Vault> {
    pub inner: V,
    pub calls: RefCell<Vec<String>>,
    pub on_unlock: Option<Box<dyn Fn()>>,
}

impl<V: Vault> RecordingVault<V> {
    pub fn new(inner: V) -> Self {
        Self {
            inner,
            calls: RefCell::default(),
            on_unlock: None,
        }
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }

    pub fn card_requests(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter_map(|c| c.strip_prefix("card ").map(str::to_string))
            .collect()
    }

    pub fn secret_requests(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter_map(|c| c.strip_prefix("secret ").map(str::to_string))
            .collect()
    }
}

impl<V: Vault> Vault for RecordingVault<V> {
    fn status(&self) -> Result<VaultStatus, VaultError> {
        self.calls.borrow_mut().push("status".into());
        self.inner.status()
    }
    fn unlock(&self) -> Result<(), VaultError> {
        self.calls.borrow_mut().push("unlock".into());
        let r = self.inner.unlock();
        if let Some(h) = &self.on_unlock {
            h();
        }
        r
    }
    fn lock(&self) -> Result<(), VaultError> {
        self.calls.borrow_mut().push("lock".into());
        self.inner.lock()
    }
    fn sync(&self) -> Result<(), VaultError> {
        self.calls.borrow_mut().push("sync".into());
        self.inner.sync()
    }
    fn list(&self) -> Result<Vec<LoginMeta>, VaultError> {
        self.calls.borrow_mut().push("list".into());
        self.inner.list()
    }
    // Both by hand: the trait's defaults would hide the inner vault's cards.
    fn list_all(&self) -> Result<VaultIndex, VaultError> {
        self.calls.borrow_mut().push("list".into());
        self.inner.list_all()
    }
    fn card(&self, id: &str) -> Result<CardSecret, VaultError> {
        self.calls.borrow_mut().push(format!("card {id}"));
        self.inner.card(id)
    }
    fn secret(&self, id: &str) -> Result<LoginSecret, VaultError> {
        self.calls.borrow_mut().push(format!("secret {id}"));
        self.inner.secret(id)
    }
    fn totp(&self, id: &str) -> Result<Zeroizing<String>, VaultError> {
        self.calls.borrow_mut().push(format!("totp {id}"));
        self.inner.totp(id)
    }
}
