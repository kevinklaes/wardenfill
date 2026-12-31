//! The behaviour of the windows for saving a login, with no UI (spec:
//! login-save). The macOS panel shows these models and passes keys and texts
//! on; tests drive the same models.
//!
//! Return goes on, Escape cancels. A model that closed stays closed, and has
//! forgotten what was entered.

use std::time::Instant;

use zeroize::Zeroizing;

use crate::passgen::{DEFAULT_LENGTH, LENGTHS};
use crate::save::{
    Closed, Generate, NewPassword, PasswordWay, SaveAnswer, SaveChoice, SaveConfirm, SaveInput,
    SaveRequest, SaveTarget,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Return,
    Escape,
    /// To the row or button before. Nothing in the form.
    Previous,
    /// To the next row or button. Nothing in the form.
    Next,
    /// Click on this row or button (0 = first). Nothing in the form.
    Click(usize),
}

/// Whether a window has to close by itself. A lock counts before the time.
fn must_close(now: Instant, until: Instant, interrupted: bool) -> Option<Closed> {
    if interrupted {
        Some(Closed::Interrupted)
    } else if now >= until {
        Some(Closed::TimedOut)
    } else {
        None
    }
}

const EMPTY: &str = "Type a password first.";
const LINE_BREAK: &str = "A password can't have a line break.";
const LENGTH: &str = "The length has to be from 8 to 64.";
const USERNAME: &str = "The username has a character that can't be saved, such as a line break.";

/// The form: username, and a password that is typed or generated.
pub struct SaveModel {
    request: SaveRequest,
    until: Instant,
    username: String,
    way: PasswordWay,
    typed: Zeroizing<String>,
    /// `None`: what was entered isn't a number.
    length: Option<usize>,
    symbols: bool,
    problem: Option<&'static str>,
    closed: Option<Closed>,
}

impl std::fmt::Debug for SaveModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SaveModel(<redacted>)")
    }
}

impl SaveModel {
    pub fn new(request: SaveRequest, until: Instant) -> Self {
        Self {
            way: match request.generate {
                Generate::Allowed { .. } => request.way,
                Generate::Refused(_) => PasswordWay::Type,
            },
            request,
            until,
            username: String::new(),
            typed: Zeroizing::default(),
            length: Some(DEFAULT_LENGTH),
            symbols: true,
            problem: None,
            closed: None,
        }
    }

    pub fn title(&self) -> String {
        format!("Save a login for {}", self.request.host)
    }

    pub fn notes(&self) -> &[String] {
        &self.request.notes
    }

    /// Usernames to choose from.
    pub fn usernames(&self) -> &[String] {
        &self.request.usernames
    }

    pub fn way(&self) -> PasswordWay {
        self.way
    }

    pub fn can_generate(&self) -> bool {
        matches!(self.request.generate, Generate::Allowed { .. })
    }

    /// What to say beside "Generate a password".
    pub fn generate_hint(&self) -> Option<&'static str> {
        match self.request.generate {
            Generate::Allowed { will_fill: true } => None,
            Generate::Allowed { will_fill: false } => {
                Some("The password is only saved: no password field on the page has the focus.")
            }
            Generate::Refused(hint) => Some(hint),
        }
    }

    pub fn length(&self) -> Option<usize> {
        self.length
    }

    pub fn symbols(&self) -> bool {
        self.symbols
    }

    /// Why the last Return, or the last choice, wasn't accepted.
    pub fn problem(&self) -> Option<&'static str> {
        self.problem
    }

    pub fn set_username(&mut self, text: &str) {
        if self.closed.is_none() {
            self.problem = None;
            self.username = text.to_owned();
        }
    }

    /// Generate or type. Generating stays off where it is refused.
    pub fn set_way(&mut self, way: PasswordWay) {
        self.problem = None;
        match (way, self.request.generate) {
            (PasswordWay::Generate, Generate::Refused(hint)) => self.problem = Some(hint),
            _ => self.way = way,
        }
    }

    /// The whole text of the password field. The text before is wiped.
    pub fn set_password(&mut self, text: Zeroizing<String>) {
        if self.closed.is_none() {
            self.problem = None;
            self.typed = text;
        }
    }

    /// The text of the field for the length.
    pub fn set_length(&mut self, text: &str) {
        self.problem = None;
        self.length = text.trim().parse().ok();
    }

    pub fn set_symbols(&mut self, symbols: bool) {
        self.symbols = symbols;
    }

    /// Feeds one key. Returns something once the window should close.
    pub fn key(&mut self, key: Key) -> Option<Result<SaveInput, Closed>> {
        if let Some(closed) = self.closed {
            return Some(Err(closed));
        }
        match key {
            Key::Escape => Some(Err(self.close(Closed::Cancelled))),
            Key::Return => match self.input() {
                Ok(input) => {
                    // Handed over once; another key can't get it again.
                    self.close(Closed::Cancelled);
                    Some(Ok(input))
                }
                Err(problem) => {
                    self.problem = Some(problem);
                    None
                }
            },
            Key::Previous | Key::Next | Key::Click(_) => None,
        }
    }

    /// Looks at the time and at the interrupt flag. Returns something once the
    /// window should close.
    pub fn tick(&mut self, now: Instant, interrupted: bool) -> Option<Closed> {
        if self.closed.is_none() {
            let why = must_close(now, self.until, interrupted)?;
            self.close(why);
        }
        self.closed
    }

    fn close(&mut self, why: Closed) -> Closed {
        self.username.clear();
        self.typed = Zeroizing::default();
        self.closed = Some(why);
        why
    }

    /// What was entered, or why it can't be used. The password is taken out.
    fn input(&mut self) -> Result<SaveInput, &'static str> {
        let username = self.username.trim();
        if username
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        {
            return Err(USERNAME);
        }
        let username = (!username.is_empty()).then(|| username.to_owned());
        let password = match self.way {
            PasswordWay::Generate => NewPassword::Generate {
                length: self
                    .length
                    .filter(|length| LENGTHS.contains(length))
                    .ok_or(LENGTH)?,
                symbols: self.symbols,
            },
            PasswordWay::Type if self.typed.is_empty() => return Err(EMPTY),
            // The clients read the password up to the end of the first line.
            PasswordWay::Type if self.typed.contains(['\n', '\r']) => return Err(LINE_BREAK),
            PasswordWay::Type => NewPassword::Typed(std::mem::take(&mut self.typed)),
        };
        Ok(SaveInput { username, password })
    }
}

/// A question with fixed answers: which entry, or a confirm.
#[derive(Debug, Clone)]
pub struct QuestionModel<T> {
    /// `None` is Cancel.
    answers: Vec<Option<T>>,
    selected: Option<usize>,
    until: Instant,
    closed: Option<Closed>,
}

impl QuestionModel<SaveTarget> {
    /// The entries, then "A new login". Nothing is selected.
    pub fn choice(choice: &SaveChoice, until: Instant) -> Self {
        let entries = choice.entries.iter().map(|e| e.id.clone());
        Self {
            answers: entries
                .map(SaveTarget::Entry)
                .chain([SaveTarget::New])
                .map(Some)
                .collect(),
            selected: None,
            until,
            closed: None,
        }
    }
}

impl QuestionModel<SaveAnswer> {
    /// The buttons of the confirm. Cancel is selected.
    pub fn confirm(confirm: &SaveConfirm, until: Instant) -> Self {
        let answers: Vec<_> = confirm.buttons().iter().map(|b| b.answer).collect();
        Self {
            selected: answers.iter().position(Option::is_none),
            answers,
            until,
            closed: None,
        }
    }
}

impl<T: Clone> QuestionModel<T> {
    /// The row or button that Return takes.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Feeds one key. Returns something once the window should close.
    pub fn key(&mut self, key: Key) -> Option<Result<T, Closed>> {
        if let Some(closed) = self.closed {
            return Some(Err(closed));
        }
        let last = self.answers.len().checked_sub(1)?;
        let taken = match key {
            Key::Escape => return Some(Err(self.close(Closed::Cancelled))),
            Key::Previous => {
                self.selected = Some(self.selected.map_or(last, |i| i.saturating_sub(1)));
                return None;
            }
            Key::Next => {
                self.selected = Some(self.selected.map_or(0, |i| (i + 1).min(last)));
                return None;
            }
            Key::Return => self.selected?,
            Key::Click(i) => i,
        };
        let answer = self.answers.get(taken)?.clone();
        self.close(Closed::Cancelled);
        Some(answer.ok_or(Closed::Cancelled))
    }

    /// Looks at the time and at the interrupt flag. Returns something once the
    /// window should close.
    pub fn tick(&mut self, now: Instant, interrupted: bool) -> Option<Closed> {
        if self.closed.is_none() {
            let why = must_close(now, self.until, interrupted)?;
            self.close(why);
        }
        self.closed
    }

    fn close(&mut self, why: Closed) -> Closed {
        self.closed = Some(why);
        why
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::card::FieldHints;
    use crate::context::{resolve_save, PageContext};
    use crate::platform::{
        AppId, FieldContent, FieldKind, FocusedElement, FocusedField, ScriptUrl,
    };
    use crate::save::{SaveEntry, SaveKind, CURRENT_PASSWORD_HINT, TIME_LIMIT};
    use crate::settings::Settings;

    fn field(kind: FieldKind, url: &str, label: &str) -> FocusedField {
        FocusedField {
            focus: FocusedElement {
                token: 1,
                window_token: 2,
                kind,
                in_web_content: true,
                document_url: Some(url.into()),
                top_document_url: Some(url.into()),
                looks_like_otp: false,
                web_area_urls: vec![Some(url.into())],
                reached_window: true,
                page_token: Some(3),
                dropdown: false,
            },
            hints: FieldHints {
                labels: vec![label.into()],
                ..Default::default()
            },
            content: FieldContent::Unknown,
        }
    }

    const SHOP: &str = "https://shop.example.com/join";

    fn request(kind: FieldKind, label: &str) -> SaveRequest {
        SaveRequest::new(
            "shop.example.com".into(),
            Vec::new(),
            [],
            Some(&field(kind, SHOP, label)),
        )
    }

    fn model(kind: FieldKind, label: &str) -> SaveModel {
        SaveModel::new(request(kind, label), Instant::now() + TIME_LIMIT)
    }

    fn typing(username: &str, password: &str) -> SaveModel {
        let mut m = model(FieldKind::Other, "");
        m.set_username(username);
        m.set_password(Zeroizing::new(password.into()));
        m
    }

    fn typed(password: &str) -> NewPassword {
        NewPassword::Typed(Zeroizing::new(password.into()))
    }

    fn page(url: &str) -> PageContext {
        let app = AppId {
            bundle_id: "com.kagi.kagimacOS".into(),
            pid: 1,
            name: "Orion".into(),
        };
        let settings = Settings {
            http_allowlist: vec!["bücher.example".into(), "xn--bcher-kva.example".into()],
            ..Default::default()
        };
        let focus = field(FieldKind::Secure, url, "Password").focus;
        resolve_save(
            Some(app),
            Some(focus),
            |_| ScriptUrl::Url(url.into()),
            &settings,
        )
        .unwrap()
    }

    #[test]
    fn save_020_the_form_names_the_host_and_offers_saved_usernames() {
        let ctx = page("http://bücher.example/join?token=abc");
        assert!(ctx.not_encrypted);
        let request = SaveRequest::new(
            ctx.url.host(),
            vec!["Not encrypted".into()],
            ["alice", "", " ", "bob", "alice"].map(String::from),
            None,
        );
        let mut m = SaveModel::new(request, Instant::now() + TIME_LIMIT);
        assert_eq!(m.title(), "Save a login for xn--bcher-kva.example");
        assert_eq!(m.notes(), ["Not encrypted"]);
        assert_eq!(m.usernames(), ["alice", "bob"]);

        // Nothing is entered at the start, and the username may stay empty.
        assert_eq!(m.key(Key::Return), None);
        m.set_password(Zeroizing::new("wfsecret-a".into()));
        let input = m.key(Key::Return).unwrap().unwrap();
        assert_eq!(input.username, None);
    }

    #[test]
    fn save_021_generate_or_type() {
        // A password field: generating is selected, with 20 and symbols.
        let mut m = model(FieldKind::Secure, "New password");
        assert_eq!(m.way(), PasswordWay::Generate);
        assert_eq!(m.generate_hint(), None);
        let generated = |length, symbols| NewPassword::Generate { length, symbols };
        let input = m.key(Key::Return).unwrap().unwrap();
        assert_eq!(input.password, generated(20, true));

        // Length and symbols can be changed.
        for length in [8, 64] {
            let mut m = model(FieldKind::Secure, "New password");
            m.set_length(&format!(" {length} "));
            m.set_symbols(false);
            let input = m.key(Key::Return).unwrap().unwrap();
            assert_eq!(input.password, generated(length, false));
        }

        // No password field: typing is selected; generating only saves.
        for (kind, label) in [
            (FieldKind::Other, ""),
            (FieldKind::Text, "Username"),
            (FieldKind::Text, "New password"),
        ] {
            let mut m = model(kind, label);
            assert_eq!(m.way(), PasswordWay::Type, "{label}");
            assert!(m.can_generate());
            assert!(m.generate_hint().unwrap().contains("only saved"));
            m.set_way(PasswordWay::Generate);
            let input = m.key(Key::Return).unwrap().unwrap();
            assert_eq!(input.password, generated(20, true));
        }
        let nothing = SaveRequest::new("shop.example.com".into(), Vec::new(), [], None);
        assert_eq!(nothing.way, PasswordWay::Type);
        assert_eq!(nothing.generate, Generate::Allowed { will_fill: false });

        // The other way round, from generating to typing.
        let mut m = model(FieldKind::Secure, "New password");
        m.set_way(PasswordWay::Type);
        m.set_password(Zeroizing::new("wfsecret-b".into()));
        let input = m.key(Key::Return).unwrap().unwrap();
        assert_eq!(input.password, typed("wfsecret-b"));
    }

    #[test]
    fn a_field_for_the_current_password_allows_typing_only() {
        for kind in [FieldKind::Secure, FieldKind::Text] {
            let mut m = model(kind, "Current password");
            assert_eq!(m.way(), PasswordWay::Type);
            assert!(!m.can_generate());
            assert_eq!(m.generate_hint(), Some(CURRENT_PASSWORD_HINT));
            m.set_way(PasswordWay::Generate);
            assert_eq!(m.way(), PasswordWay::Type);
            assert_eq!(m.problem(), Some(CURRENT_PASSWORD_HINT));
            assert_eq!(m.key(Key::Return), None);

            m.set_password(Zeroizing::new("wfsecret-c".into()));
            let input = m.key(Key::Return).unwrap().unwrap();
            assert_eq!(input.password, typed("wfsecret-c"));
        }
        // Also if the request says otherwise.
        let mut r = request(FieldKind::Secure, "Current password");
        r.way = PasswordWay::Generate;
        let m = SaveModel::new(r, Instant::now() + TIME_LIMIT);
        assert_eq!(m.way(), PasswordWay::Type);
    }

    #[test]
    fn save_022_input_that_cannot_be_saved_keeps_the_form_open() {
        for (username, password, problem) in [
            ("alice", "", EMPTY),
            ("alice", "wfsecret\nd", LINE_BREAK),
            ("alice", "wfsecret-d\r", LINE_BREAK),
            ("alice", "\n", LINE_BREAK),
            ("ali\nce", "wfsecret-d", USERNAME),
            ("ali\0ce", "wfsecret-d", USERNAME),
            ("ali\tce", "wfsecret-d", USERNAME),
            ("ali\u{2028}ce", "wfsecret-d", USERNAME),
        ] {
            let mut m = typing(username, password);
            assert_eq!(m.problem(), None);
            assert_eq!(m.key(Key::Return), None, "{username:?}");
            assert_eq!(m.problem(), Some(problem), "{username:?}");
            // Put right, it goes on.
            m.set_username("alice");
            m.set_password(Zeroizing::new("wfsecret-d".into()));
            assert_eq!(m.problem(), None);
            assert!(matches!(m.key(Key::Return), Some(Ok(_))));
        }
        for length in ["7", "65", "0", "-8", "", "many", "20.5"] {
            let mut m = model(FieldKind::Secure, "New password");
            m.set_length(length);
            assert_eq!(m.key(Key::Return), None, "{length:?}");
            assert_eq!(m.problem(), Some(LENGTH), "{length:?}");
            // The length doesn't matter for a typed password.
            m.set_way(PasswordWay::Type);
            m.set_password(Zeroizing::new("wfsecret-d".into()));
            assert!(matches!(m.key(Key::Return), Some(Ok(_))));
        }
    }

    #[test]
    fn save_023_the_password_is_kept_exactly_as_typed() {
        for password in [
            "#a b ",
            "  wfsecret  ",
            " ",
            "-wfsecret",
            "tab\tinside",
            "\"quotes\" 'and' \\",
            "pässwörd ✓",
            "x",
        ] {
            let mut m = typing("  alice@example.com ", password);
            let input = m.key(Key::Return).unwrap().unwrap();
            assert_eq!(input.password, typed(password));
            assert_eq!(input.username.as_deref(), Some("alice@example.com"));
        }
        // Spaces inside a username stay, and one of spaces only is none.
        for (username, kept) in [("alice b", Some("alice b")), ("  ", None)] {
            let input = typing(username, "x").key(Key::Return).unwrap().unwrap();
            assert_eq!(input.username.as_deref(), kept);
        }
    }

    fn assert_forgotten(m: &mut SaveModel, why: Closed) {
        assert!(m.username.is_empty() && m.typed.is_empty());
        // Nothing goes in or comes out any more.
        m.set_username("alice");
        m.set_password(Zeroizing::new("wfsecret-e".into()));
        assert!(m.username.is_empty() && m.typed.is_empty());
        m.set_way(PasswordWay::Generate);
        assert_eq!(m.key(Key::Return), Some(Err(why)));
        assert_eq!(m.tick(Instant::now(), true), Some(why));
    }

    #[test]
    fn a_form_that_closes_forgets_what_was_entered() {
        let mut m = typing("alice", "wfsecret-e");
        assert_eq!(m.key(Key::Escape), Some(Err(Closed::Cancelled)));
        assert_forgotten(&mut m, Closed::Cancelled);

        let mut m = typing("alice", "wfsecret-e");
        let until = m.until;
        let before = until - Duration::from_millis(1);
        assert_eq!(m.tick(before, false), None);
        assert!(!m.typed.is_empty());
        assert_eq!(m.tick(until, false), Some(Closed::TimedOut));
        assert_forgotten(&mut m, Closed::TimedOut);

        let mut m = typing("alice", "wfsecret-e");
        assert_eq!(m.tick(before, true), Some(Closed::Interrupted));
        assert_forgotten(&mut m, Closed::Interrupted);

        // What was handed over isn't kept either.
        let mut m = typing("alice", "wfsecret-e");
        assert!(matches!(m.key(Key::Return), Some(Ok(_))));
        assert_forgotten(&mut m, Closed::Cancelled);
    }

    #[test]
    fn other_keys_do_nothing_in_the_form() {
        let mut m = typing("alice", "wfsecret-f");
        for key in [Key::Previous, Key::Next, Key::Click(0)] {
            assert_eq!(m.key(key), None);
        }
        assert!(!format!("{m:?}").contains("wfsecret"));
    }

    fn update() -> SaveConfirm {
        SaveConfirm {
            host: "shop.example.com".into(),
            username: Some("alice".into()),
            kind: SaveKind::Update {
                entry: "My shop".into(),
                had_password: true,
                generated: false,
            },
        }
    }

    #[test]
    fn return_in_a_confirm_cancels() {
        let until = Instant::now() + TIME_LIMIT;
        for kind in [SaveKind::Site, SaveKind::New, update().kind] {
            let confirm = SaveConfirm { kind, ..update() };
            let mut m = QuestionModel::confirm(&confirm, until);
            assert_eq!(m.selected(), Some(0));
            assert_eq!(m.key(Key::Return), Some(Err(Closed::Cancelled)));
        }
    }

    #[test]
    fn a_confirm_is_answered_by_choosing_a_button() {
        let until = Instant::now() + TIME_LIMIT;
        let press = |keys: &[Key]| {
            let mut m = QuestionModel::confirm(&update(), until);
            keys.iter().find_map(|k| m.key(*k))
        };
        let cancelled = Some(Err(Closed::Cancelled));
        let (update, new) = (Some(Ok(SaveAnswer::Update)), Some(Ok(SaveAnswer::New)));
        assert_eq!(press(&[Key::Click(0)]), cancelled);
        assert_eq!(press(&[Key::Click(1)]), update);
        assert_eq!(press(&[Key::Click(2)]), new);
        assert_eq!(press(&[Key::Click(3)]), None);
        assert_eq!(press(&[Key::Next, Key::Return]), update);
        assert_eq!(press(&[Key::Next, Key::Previous, Key::Return]), cancelled);
        assert_eq!(press(&[Key::Next, Key::Escape]), cancelled);
        let past_the_end = [Key::Next, Key::Next, Key::Next, Key::Return];
        assert_eq!(press(&past_the_end), new);
    }

    #[test]
    fn several_entries_have_none_selected() {
        let entry = |id: &str| SaveEntry {
            id: id.into(),
            name: "Shop".into(),
            folder: None,
        };
        let choice = SaveChoice {
            host: "shop.example.com".into(),
            username: Some("alice".into()),
            entries: vec![entry("a"), entry("b")],
        };
        let until = Instant::now() + TIME_LIMIT;
        let press = |keys: &[Key]| {
            let mut m = QuestionModel::choice(&choice, until);
            assert_eq!(m.selected(), None);
            keys.iter().find_map(|k| m.key(*k))
        };
        assert_eq!(press(&[Key::Return, Key::Return]), None);
        let a = Some(Ok(SaveTarget::Entry("a".into())));
        assert_eq!(press(&[Key::Next, Key::Return]), a);
        assert_eq!(press(&[Key::Click(0)]), a);
        assert_eq!(
            press(&[Key::Previous, Key::Return]),
            Some(Ok(SaveTarget::New))
        );
        assert_eq!(press(&[Key::Click(2)]), Some(Ok(SaveTarget::New)));
        assert_eq!(press(&[Key::Escape]), Some(Err(Closed::Cancelled)));
    }

    #[test]
    fn a_question_closes_on_time_and_on_a_lock() {
        let until = Instant::now() + TIME_LIMIT;
        let mut m = QuestionModel::confirm(&update(), until);
        assert_eq!(m.tick(until - Duration::from_millis(1), false), None);
        assert_eq!(m.tick(until, false), Some(Closed::TimedOut));
        assert_eq!(m.key(Key::Click(1)), Some(Err(Closed::TimedOut)));

        let mut m = QuestionModel::confirm(&update(), until);
        assert_eq!(m.tick(until, true), Some(Closed::Interrupted));
        assert_eq!(m.key(Key::Click(1)), Some(Err(Closed::Interrupted)));
    }
}
