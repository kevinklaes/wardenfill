//! Focus guard and chunked typing (spec: credential-fill, FILL-020…022).

use crate::context::{card_place, CardPlace, PageContext};
use crate::page::PageUrl;
use crate::platform::{AppId, FieldKind, FocusedElement, Platform};
use crate::settings::Settings;

/// Characters typed between focus checks.
pub const CHUNK: usize = 8;

/// What the fill started with. Every check compares the live state to it.
#[derive(Debug, Clone)]
pub struct FocusGuard {
    bundle_id: String,
    pid: i32,
    window_token: u64,
    element_token: u64,
    host: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason {
    AppChanged,
    WindowChanged,
    FocusChanged,
    SiteChanged,
    /// After Tab the next field is not a password field (two-step login).
    NextFieldNotPassword,
}

impl StopReason {
    pub fn message(&self) -> &'static str {
        match self {
            Self::AppChanged | Self::WindowChanged | Self::FocusChanged | Self::SiteChanged => {
                "Fill stopped: focus changed."
            }
            Self::NextFieldNotPassword => {
                "Username filled. Press the hotkey again in the password field."
            }
        }
    }
}

fn host_of(f: &FocusedElement) -> Option<String> {
    f.document_url
        .as_deref()
        .and_then(|u| PageUrl::parse(u).ok())
        .map(|u| u.host())
}

impl FocusGuard {
    pub fn new(ctx: &PageContext) -> Self {
        Self {
            bundle_id: ctx.app.bundle_id.clone(),
            pid: ctx.app.pid,
            window_token: ctx.focus.window_token,
            element_token: ctx.focus.token,
            host: ctx.url.host(),
        }
    }

    /// Checks that the same app, window, element and site still have focus.
    pub fn check(&self, p: &dyn Platform) -> Result<FocusedElement, StopReason> {
        let app = p.frontmost_app().ok_or(StopReason::AppChanged)?;
        if app.bundle_id != self.bundle_id || app.pid != self.pid {
            return Err(StopReason::AppChanged);
        }
        let f = p.focused_element().ok_or(StopReason::FocusChanged)?;
        if f.window_token != self.window_token {
            return Err(StopReason::WindowChanged);
        }
        if f.token != self.element_token {
            return Err(StopReason::FocusChanged);
        }
        if let Some(h) = host_of(&f) {
            if h != self.host {
                return Err(StopReason::SiteChanged);
            }
        }
        if f.kind == FieldKind::Other {
            return Err(StopReason::FocusChanged);
        }
        Ok(f)
    }

    /// After pressing Tab: accept the newly focused element as the field to
    /// type into, if it is a password field in the same window and site.
    pub fn advance_to_password(&mut self, p: &dyn Platform) -> Result<(), StopReason> {
        let app = p.frontmost_app().ok_or(StopReason::AppChanged)?;
        if app.bundle_id != self.bundle_id || app.pid != self.pid {
            return Err(StopReason::AppChanged);
        }
        let f = p.focused_element().ok_or(StopReason::FocusChanged)?;
        if f.window_token != self.window_token {
            return Err(StopReason::WindowChanged);
        }
        if let Some(h) = host_of(&f) {
            if h != self.host {
                return Err(StopReason::SiteChanged);
            }
        }
        if f.kind != FieldKind::Secure || f.token == self.element_token {
            return Err(StopReason::NextFieldNotPassword);
        }
        self.element_token = f.token;
        Ok(())
    }
}

/// What typing into one card field started with. Stricter than `FocusGuard`:
/// it knows the tab, and a site that can't be read stops the typing too.
#[derive(Debug, Clone)]
pub struct CardGuard {
    bundle_id: String,
    pid: i32,
    window_token: u64,
    page_token: u64,
    element_token: u64,
    tab_host: String,
    frame_host: String,
}

impl CardGuard {
    /// `place` is what `card_place` gave for `focus`.
    pub fn new(app: &AppId, focus: &FocusedElement, place: &CardPlace) -> Self {
        Self {
            bundle_id: app.bundle_id.clone(),
            pid: app.pid,
            window_token: focus.window_token,
            page_token: place.page_token,
            element_token: focus.token,
            tab_host: place.tab.host(),
            frame_host: place.frame.host(),
        }
    }

    /// Checks that the same app, window, tab, element and both sites still
    /// have focus.
    pub fn check(&self, p: &dyn Platform) -> Result<(), StopReason> {
        let app = p.frontmost_app().ok_or(StopReason::AppChanged)?;
        if app.bundle_id != self.bundle_id || app.pid != self.pid {
            return Err(StopReason::AppChanged);
        }
        let f = p.focused_element().ok_or(StopReason::FocusChanged)?;
        if f.window_token != self.window_token {
            return Err(StopReason::WindowChanged);
        }
        if f.token != self.element_token || f.kind == FieldKind::Other {
            return Err(StopReason::FocusChanged);
        }
        let place = card_place(&f).map_err(|_| StopReason::SiteChanged)?;
        if place.page_token != self.page_token
            || place.tab.host() != self.tab_host
            || place.frame.host() != self.frame_host
        {
            return Err(StopReason::SiteChanged);
        }
        Ok(())
    }
}

/// Types `text` in chunks, checking the guard before each chunk. Stops at
/// once on any change; characters already typed stay.
pub fn type_guarded(
    p: &dyn Platform,
    guard: &FocusGuard,
    text: &str,
    settings: &Settings,
) -> Result<(), StopReason> {
    type_chunks(p, text, settings, false, || guard.check(p).map(|_| ()))
}

/// Like `type_guarded`, but checks once more right before the last character.
/// So `Ok` means that the focus was still in the field when the field got its
/// last character, and a move after that is the page going on.
pub fn type_card(
    p: &dyn Platform,
    guard: &CardGuard,
    text: &str,
    settings: &Settings,
) -> Result<(), StopReason> {
    type_chunks(p, text, settings, true, || guard.check(p))
}

/// Types slices of `text` itself: a copy would have to be wiped on every way
/// out.
fn type_chunks(
    p: &dyn Platform,
    text: &str,
    settings: &Settings,
    last_alone: bool,
    check: impl Fn() -> Result<(), StopReason>,
) -> Result<(), StopReason> {
    let mut rest = text;
    let mut left = text.chars().count();
    while left > 0 {
        let count = if last_alone && left > 1 {
            CHUNK.min(left - 1)
        } else {
            CHUNK.min(left)
        };
        let end = rest
            .char_indices()
            .nth(count)
            .map_or(rest.len(), |(i, _)| i);
        let (chunk, after) = rest.split_at(end);
        check()?;
        p.type_text(chunk);
        if !settings.key_delay().is_zero() {
            p.sleep(settings.key_delay() * count as u32);
        }
        rest = after;
        left -= count;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{resolve, Browser};
    use crate::platform::{FocusedField, ScriptUrl, Signer};
    use std::cell::{Cell, RefCell};
    use std::time::{Duration, Instant};

    const SHOP: &str = "https://shop.example.com/pay";
    const PAY: &str = "https://pay.example.net/number";
    /// Invented: no card company uses numbers that start with 9999.
    const NUMBER: &str = "9999000011112222";

    type Change = Box<dyn Fn(&mut Option<AppId>, &mut Option<FocusedElement>)>;

    /// A focused field that changes after so many characters.
    struct Screen {
        app: RefCell<Option<AppId>>,
        focus: RefCell<Option<FocusedElement>>,
        typed: RefCell<Vec<String>>,
        change: Option<(usize, Change)>,
        slept: Cell<Duration>,
    }

    impl Screen {
        /// A card field in a payment frame.
        fn new() -> Self {
            let urls = vec![Some(PAY.to_string()), Some(SHOP.to_string())];
            Self {
                app: RefCell::new(Some(AppId {
                    bundle_id: "org.mozilla.firefox".into(),
                    pid: 7,
                    name: "Firefox".into(),
                })),
                focus: RefCell::new(Some(FocusedElement {
                    token: 1,
                    window_token: 2,
                    kind: FieldKind::Text,
                    in_web_content: true,
                    document_url: urls[0].clone(),
                    top_document_url: urls[1].clone(),
                    looks_like_otp: false,
                    web_area_urls: urls,
                    reached_window: true,
                    page_token: Some(3),
                    dropdown: false,
                })),
                typed: RefCell::default(),
                change: None,
                slept: Cell::default(),
            }
        }

        fn changing(
            after: usize,
            change: impl Fn(&mut Option<AppId>, &mut Option<FocusedElement>) + 'static,
        ) -> Self {
            Self {
                change: Some((after, Box::new(change))),
                ..Self::new()
            }
        }

        fn guard(&self) -> CardGuard {
            let focus = self.focus.borrow().clone().unwrap();
            let place = card_place(&focus).unwrap();
            CardGuard::new(self.app.borrow().as_ref().unwrap(), &focus, &place)
        }

        fn chunks(&self) -> Vec<String> {
            self.typed.borrow().clone()
        }

        fn typed(&self) -> String {
            self.typed.borrow().concat()
        }
    }

    impl Platform for Screen {
        fn accessibility_trusted(&self) -> bool {
            true
        }
        fn permission_setting(&self) -> &'static str {
            ""
        }
        fn focus_read_refused(&self) -> bool {
            false
        }
        fn frontmost_app(&self) -> Option<AppId> {
            self.app.borrow().clone()
        }
        fn focused_element(&self) -> Option<FocusedElement> {
            self.focus.borrow().clone()
        }
        fn focused_field(&self) -> Option<FocusedField> {
            panic!("a guard reads the hints")
        }
        fn password_field(&self) -> Option<FocusedField> {
            panic!("a guard reads a password field")
        }
        fn script_tab_url(&self, _: &Browser) -> ScriptUrl {
            panic!("a guard asks AppleScript")
        }
        fn app_signer(&self, _: &AppId) -> Signer {
            Signer::Unsigned
        }
        fn type_text(&self, text: &str) {
            self.typed.borrow_mut().push(text.into());
            if let Some((after, change)) = &self.change {
                if self.typed().chars().count() >= *after {
                    change(&mut self.app.borrow_mut(), &mut self.focus.borrow_mut());
                }
            }
        }
        fn press_tab(&self) {
            panic!("Tab")
        }
        fn press_return(&self) {
            panic!("Return")
        }
        fn set_clipboard_concealed(&self, _: &str, _: Duration) {
            panic!("clipboard")
        }
        fn notify(&self, _: &str) {}
        fn now(&self) -> Instant {
            Instant::now()
        }
        fn sleep(&self, d: Duration) {
            self.slept.set(self.slept.get() + d);
        }
        fn unix_time(&self) -> u64 {
            0
        }
    }

    #[test]
    fn type_card_types_the_last_character_on_its_own() {
        let settings = Settings {
            key_delay_ms: 2,
            ..Default::default()
        };
        for (text, chunks) in [
            (NUMBER, vec!["99990000", "1111222", "2"]),
            ("999900001", vec!["99990000", "1"]),
            ("99990000", vec!["9999000", "0"]),
            ("12", vec!["1", "2"]),
            ("7", vec!["7"]),
            ("", vec![]),
            ("Zoë Müller", vec!["Zoë Müll", "e", "r"]),
        ] {
            let p = Screen::new();
            assert_eq!(type_card(&p, &p.guard(), text, &settings), Ok(()));
            assert_eq!(p.chunks(), chunks, "{text}");
            assert_eq!(
                p.slept.get(),
                Duration::from_millis(2 * text.chars().count() as u64)
            );
        }
    }

    #[test]
    fn card_090_stops_within_eight_characters() {
        type Case = (&'static str, StopReason, Change);
        let cases: Vec<Case> = vec![
            (
                "app",
                StopReason::AppChanged,
                Box::new(|a, _| a.as_mut().unwrap().bundle_id = "com.example.other".into()),
            ),
            (
                "process",
                StopReason::AppChanged,
                Box::new(|a, _| a.as_mut().unwrap().pid = 8),
            ),
            ("no app", StopReason::AppChanged, Box::new(|a, _| *a = None)),
            (
                "window",
                StopReason::WindowChanged,
                Box::new(|_, f| f.as_mut().unwrap().window_token = 9),
            ),
            (
                "field",
                StopReason::FocusChanged,
                Box::new(|_, f| f.as_mut().unwrap().token = 9),
            ),
            (
                "no field",
                StopReason::FocusChanged,
                Box::new(|_, f| *f = None),
            ),
            (
                "not a text field",
                StopReason::FocusChanged,
                Box::new(|_, f| f.as_mut().unwrap().kind = FieldKind::Other),
            ),
            // Both tabs show the same site.
            (
                "tab",
                StopReason::SiteChanged,
                Box::new(|_, f| f.as_mut().unwrap().page_token = Some(9)),
            ),
        ];
        for (name, reason, change) in cases {
            let p = Screen::changing(1, change);
            let stopped = type_card(&p, &p.guard(), NUMBER, &Settings::default());
            assert_eq!(stopped, Err(reason), "{name}");
            assert_eq!(p.typed(), NUMBER[..CHUNK], "{name}");
        }
    }

    #[test]
    fn card_091_stops_when_a_host_changes_or_cannot_be_read() {
        fn at(f: &mut Option<FocusedElement>, frame: Option<&str>, tab: Option<&str>) {
            let f = f.as_mut().unwrap();
            f.document_url = frame.map(Into::into);
            f.top_document_url = tab.map(Into::into);
            f.web_area_urls = vec![f.document_url.clone(), f.top_document_url.clone()];
        }
        let other = "https://other.example.org/";
        let cases: Vec<(&str, Change)> = vec![
            ("tab", Box::new(move |_, f| at(f, Some(PAY), Some(other)))),
            (
                "frame",
                Box::new(move |_, f| at(f, Some(other), Some(SHOP))),
            ),
            ("no tab", Box::new(|_, f| at(f, Some(PAY), None))),
            ("no frame", Box::new(|_, f| at(f, None, Some(SHOP)))),
            (
                "http",
                Box::new(|_, f| at(f, Some("http://pay.example.net/"), Some(SHOP))),
            ),
            (
                "frame in between",
                Box::new(move |_, f| {
                    let urls = &mut f.as_mut().unwrap().web_area_urls;
                    urls.insert(1, Some(other.into()));
                }),
            ),
            (
                "a walk that ends early",
                Box::new(|_, f| f.as_mut().unwrap().reached_window = false),
            ),
        ];
        for (name, change) in cases {
            let p = Screen::changing(1, change);
            let stopped = type_card(&p, &p.guard(), NUMBER, &Settings::default());
            assert_eq!(stopped, Err(StopReason::SiteChanged), "{name}");
            assert_eq!(p.typed(), NUMBER[..CHUNK], "{name}");
        }
    }

    #[test]
    fn card_090_stops_right_before_the_last_character() {
        let moves = |after| Screen::changing(after, |_, f| f.as_mut().unwrap().token = 9);
        let n = NUMBER.len();

        let p = moves(n - 1);
        let stopped = type_card(&p, &p.guard(), NUMBER, &Settings::default());
        assert_eq!(stopped, Err(StopReason::FocusChanged));
        assert_eq!(p.typed(), NUMBER[..n - 1]);

        // After the last character it is the page going on.
        let p = moves(n);
        assert_eq!(
            type_card(&p, &p.guard(), NUMBER, &Settings::default()),
            Ok(())
        );
        assert_eq!(p.typed(), NUMBER);
    }

    #[test]
    fn card_090_types_nothing_if_the_focus_moved_before() {
        let p = Screen::new();
        let guard = p.guard();
        p.focus.borrow_mut().as_mut().unwrap().token = 9;
        assert_eq!(
            type_card(&p, &guard, "7", &Settings::default()),
            Err(StopReason::FocusChanged)
        );
        assert_eq!(p.typed(), "");
    }

    /// Logins: full chunks to the end, and a missing address passes.
    #[test]
    fn type_guarded_is_as_before_for_logins() {
        let login = |p: &Screen| {
            let mut focus = p.focus.borrow_mut();
            let f = focus.as_mut().unwrap();
            f.document_url = Some(SHOP.into());
            let settings = Settings::default();
            let ctx = resolve(
                p.app.borrow().clone(),
                Some(f.clone()),
                |_| panic!("Firefox has no AppleScript"),
                &settings,
            );
            FocusGuard::new(&ctx.unwrap())
        };
        let p = Screen::changing(8, |_, f| f.as_mut().unwrap().document_url = None);
        let typed = type_guarded(&p, &login(&p), "correct horse 16", &Settings::default());
        assert_eq!(typed, Ok(()));
        assert_eq!(p.chunks(), ["correct ", "horse 16"]);

        let p = Screen::changing(8, |_, f| f.as_mut().unwrap().token = 9);
        let typed = type_guarded(&p, &login(&p), "correct horse 16", &Settings::default());
        assert_eq!(typed, Err(StopReason::FocusChanged));
        assert_eq!(p.chunks(), ["correct "]);
    }
}
