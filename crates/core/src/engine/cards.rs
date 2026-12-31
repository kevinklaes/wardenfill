//! Filling a payment card: which fields take this path, the pick that is
//! remembered for two minutes, the confirms, and the go through the form.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use log::info;

use super::{refusal, single_source_question, source_notes, Engine, FillOutcome, Stopwatch};
use super::{Trigger, FOLLOW_UP_WINDOW};
use crate::card::{recognise, value_for, CardIndex, CardPart, CardReport, CardSecret};
use crate::card::{End, FieldHints, Recognised, Why};
use crate::context::{card_place, resolve_card, CardContext, CardPlace, Refusal};
use crate::fill::{type_card, CardGuard, StopReason};
use crate::loghash;
use crate::page::PageUrl;
use crate::platform::{
    AppId, CardPickerRequest, FieldContent, FieldKind, FocusedElement, FocusedField, Picker,
    Platform,
};
use crate::settings::Settings;
use crate::vault::{Vault, VaultError};

/// The pause between two looks at the focus.
const LOOK: Duration = Duration::from_millis(40);
/// How long a page gets to move the focus on by itself after a field is full.
const PAGE_MOVES_ON: Duration = Duration::from_millis(400);
/// How long the focus gets to arrive somewhere after Tab.
const TAB_ARRIVES: Duration = Duration::from_millis(500);
/// Elements in a row that the go passes over without typing.
const MAX_PASSED_OVER: usize = 3;
/// A go that takes longer was interrupted, by a sleeping Mac for example.
const GO_LIMIT: Duration = Duration::from_secs(60);

/// The card that the user picked, for further presses on the same site. In
/// memory only, and nothing of the card but its entry ID.
#[derive(Debug, Clone)]
pub(super) struct CardPick {
    id: String,
    tab_host: String,
    /// Frame hosts that the user confirmed for this pick.
    confirmed: BTreeSet<String>,
    at: Instant,
    /// `at` can stand still while a Mac sleeps; this clock doesn't.
    at_unix: u64,
}

impl CardPick {
    fn new(p: &dyn Platform, id: String, tab_host: &str) -> Self {
        Self {
            id,
            tab_host: tab_host.to_string(),
            confirmed: BTreeSet::new(),
            at: p.now(),
            at_unix: p.unix_time(),
        }
    }

    /// Less than two minutes old on both clocks. A wall clock that was set
    /// back ends it too.
    fn is_fresh(&self, p: &dyn Platform) -> bool {
        within(p, self.at, self.at_unix, FOLLOW_UP_WINDOW)
    }

    fn allows_frame(&self, host: &str) -> bool {
        host == self.tab_host || self.confirmed.contains(host)
    }
}

/// Whether less than `limit` went by on both clocks. `Instant` can stand
/// still while a Mac sleeps; the wall clock can be set back.
fn within(p: &dyn Platform, at: Instant, at_unix: u64, limit: Duration) -> bool {
    p.now().duration_since(at) < limit
        && p.unix_time()
            .checked_sub(at_unix)
            .is_some_and(|s| Duration::from_secs(s) < limit)
}

/// Which way a press goes.
pub(super) enum Path {
    Login,
    Card {
        part: CardPart,
        field: Box<FocusedField>,
    },
}

/// The tab's host, if Accessibility shows it for sure. A frame that no card
/// may go into doesn't make the tab another one.
fn tab_host(focus: &FocusedElement) -> Option<String> {
    match card_place(focus) {
        Ok(place) => Some(place.tab.host()),
        Err(Refusal::Insecure { .. } | Refusal::CardFrameBetween { .. }) => focus
            .top_document_url
            .as_deref()
            .and_then(|u| PageUrl::parse(u).ok())
            .map(|u| u.host()),
        Err(_) => None,
    }
}

impl Engine {
    /// Forgets the pick if it is too old, or if this press isn't on the tab
    /// host it was made for. Every press comes by here, so going to another
    /// site and back asks again.
    pub(super) fn forget_card_elsewhere(
        &mut self,
        p: &dyn Platform,
        app: Option<&AppId>,
        focus: Option<&FocusedElement>,
    ) {
        let Some(pick) = &self.card_pick else { return };
        let host = focus.filter(|_| self.is_browser(app)).and_then(tab_host);
        if host.as_ref() != Some(&pick.tab_host) || !pick.is_fresh(p) {
            self.forget_card();
        }
    }

    pub(super) fn choose_path(
        &self,
        p: &dyn Platform,
        trigger: Trigger,
        app: Option<&AppId>,
        focus: Option<&FocusedElement>,
    ) -> Result<Path, FillOutcome> {
        let refused = |r: Refusal| Err(FillOutcome::Refused(r.message()));
        let in_browser = self.is_browser(app);
        let focus = match (focus.filter(|f| in_browser && f.in_web_content), trigger) {
            (Some(focus), _) => focus,
            (None, Trigger::Hotkey) => return Ok(Path::Login),
            (None, Trigger::Card(_)) if !in_browser => return refused(Refusal::CardNotInBrowser),
            (None, Trigger::Card(_)) => {
                return match refusal(p, Refusal::NotInWebContent, app.map(|a| a.name.clone())) {
                    Refusal::NotInWebContent => Err(FillOutcome::Refused(
                        "Click into the card field on the page, then try again.".into(),
                    )),
                    r => refused(r),
                }
            }
        };
        // Without the hints of this very field, a card's security code could
        // pass for a one-time code.
        let field = p
            .focused_field()
            .filter(|f| f.focus.token == focus.token && f.focus.window_token == focus.window_token)
            .ok_or_else(|| FillOutcome::Stopped(StopReason::FocusChanged.message().into()))?;

        let part = match trigger {
            Trigger::Card(part) => {
                if field.focus.kind == FieldKind::Secure && part != CardPart::SecurityCode {
                    return Err(FillOutcome::Refused(format!(
                        "This is a password field. Of a card, only the security code is typed into one, not the {}. Nothing was filled.",
                        part.label()
                    )));
                }
                Some(part)
            }
            Trigger::Hotkey => {
                match recognise(field.focus.kind, field.focus.dropdown, &field.hints) {
                    Recognised::Part(CardPart::Zip) => {
                        self.card_pick.as_ref().map(|_| CardPart::Zip)
                    }
                    Recognised::Part(part) => Some(part),
                    // In a bank's frame it can be a texted code, so there it
                    // takes a confirmed frame too.
                    Recognised::MaybeSecurityCode => self
                        .card_pick
                        .as_ref()
                        .filter(|pick| {
                            card_place(&field.focus)
                                .is_ok_and(|place| pick.allows_frame(&place.frame.host()))
                        })
                        .map(|_| CardPart::SecurityCode),
                    Recognised::None => None,
                }
            }
        };
        Ok(match part {
            Some(part) => Path::Card {
                part,
                field: Box::new(field),
            },
            None => Path::Login,
        })
    }

    /// One press in a card field, after the vault is unlocked.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_card(
        &mut self,
        p: &dyn Platform,
        vault: &dyn Vault,
        picker: &dyn Picker,
        app: Option<AppId>,
        part: CardPart,
        field: FocusedField,
        sw: &mut Stopwatch,
    ) -> FillOutcome {
        let FocusedField { focus, hints, .. } = field;
        if focus.dropdown {
            return FillOutcome::Refused(format!(
                "The {} is a dropdown here. Choose it by hand; nothing was filled.",
                part.label()
            ));
        }
        let app_name = app.as_ref().map(|a| a.name.clone());
        let script = |b: &_| p.script_tab_url(b);
        let ctx = match resolve_card(app, Some(focus), script, &self.settings) {
            Ok(c) => c,
            Err(r) => return FillOutcome::Refused(refusal(p, r, app_name).message()),
        };
        sw.lap("page address and field");
        if let Err(out) = self.check_signer(p, picker, &ctx.app, ctx.browser.name, "filled") {
            return out;
        }
        sw.lap("app signature");

        let tab = ctx.place.tab.host();
        let frame = ctx.place.frame.host();
        let remembered = self.card_pick.clone().filter(|pick| {
            !ctx.single_source && pick.tab_host == tab && self.card_name(&pick.id).is_some()
        });
        let mut pick = match remembered {
            Some(pick) => pick,
            None => {
                // A new pick inherits no confirm from an older one.
                self.forget_card();
                let picked = picker.pick_card(&self.card_request(&ctx));
                sw.lap("picker open (until you choose)");
                match picked {
                    Some(id) => CardPick::new(p, id, &tab),
                    None => return FillOutcome::Cancelled,
                }
            }
        };
        let Some(name) = self.card_name(&pick.id) else {
            return FillOutcome::Failed("The picked card is no longer in the vault.".into());
        };

        // No "always allow": every pick asks for every other company's frame.
        if !pick.allows_frame(&frame) {
            if !picker.confirm(&format!(
                "{tab} shows a payment field from {frame}. Type '{name}' into fields from {frame}?"
            )) {
                self.forget_card();
                return FillOutcome::Cancelled;
            }
            pick.confirmed.insert(frame);
        }
        if ctx.single_source && !picker.confirm(&single_source_question(&tab)) {
            return FillOutcome::Cancelled;
        }
        if !pick.is_fresh(p) {
            self.forget_card();
            return FillOutcome::Refused(
                "The card was picked more than 2 minutes ago, so nothing was filled. Press the hotkey again.".into(),
            );
        }
        let id = pick.id.clone();
        if !ctx.single_source {
            self.card_pick = Some(pick.clone());
        }

        let secret = match vault.card(&id) {
            Ok(s) => s,
            Err(e) => {
                if e == VaultError::NotFound {
                    self.forget_card();
                }
                return FillOutcome::Failed(e.to_string());
            }
        };
        sw.lap("fetch the card from the vault");

        p.return_to(&ctx.app);
        p.sleep(self.settings.focus_settle());
        sw.lap("back to the browser");
        let go = Go {
            p,
            settings: &self.settings,
            ctx: &ctx,
            pick: &pick,
            secret: &secret,
            filled: Vec::new(),
            left: Vec::new(),
            passed_over: 0,
            at: p.now(),
            at_unix: p.unix_time(),
        };
        let report = go.run(part, &hints);
        drop(secret);
        sw.lap("typing");
        log_report(&report);
        FillOutcome::Card { id, report }
    }

    fn card_name(&self, id: &str) -> Option<String> {
        match self.cards.as_ref()? {
            CardIndex::Listed(cards) => cards.iter().find(|c| c.id == id).map(|c| c.name.clone()),
            CardIndex::Unsupported { .. } => None,
        }
    }

    fn card_request(&self, ctx: &CardContext) -> CardPickerRequest {
        let (cards, empty_reason) = match &self.cards {
            Some(CardIndex::Listed(cards)) if !cards.is_empty() => (cards.clone(), None),
            Some(CardIndex::Unsupported { client }) => {
                let client = client.clone();
                let reason = VaultError::CardsUnsupported { client }.to_string();
                (Vec::new(), Some(reason))
            }
            _ => (Vec::new(), Some("No cards in the vault".into())),
        };
        let tab_host = ctx.place.tab.host();
        CardPickerRequest {
            frame_host: Some(ctx.place.frame.host()).filter(|h| *h != tab_host),
            tab_host,
            cards,
            notes: source_notes(ctx.single_source, ctx.automation_denied, ctx.browser.name),
            empty_reason,
        }
    }
}

/// One go through a payment form: it types the focused field, then the card
/// fields that follow. It knows nothing of the form's layout. Each field is
/// checked from scratch, and its position never decides its part.
struct Go<'a> {
    p: &'a dyn Platform,
    settings: &'a Settings,
    /// Where it started. App, window, tab and the tab's site stay the same.
    ctx: &'a CardContext,
    /// Knows the frame hosts that the card may go into.
    pick: &'a CardPick,
    secret: &'a CardSecret,
    filled: Vec<CardPart>,
    left: Vec<(CardPart, Why)>,
    /// Elements in a row without typing.
    passed_over: usize,
    at: Instant,
    at_unix: u64,
}

/// What happened in one element, if the go may go on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Did {
    Typed,
    PassedOver,
}

/// The focus, window, tab, app or site isn't the one it was, outside a field.
const CHANGED: End = End::Interrupted { inside: None };

impl Go<'_> {
    /// Like a login, the focused field is typed where the user put the
    /// cursor, whatever it has in it, and as the part that the press is for.
    fn run(mut self, part: CardPart, hints: &FieldHints) -> CardReport {
        let mut focus = self.ctx.focus.clone();
        let mut did = self.fill(&focus, &self.ctx.place, part, hints);
        let end = loop {
            let next = did
                .and_then(|did| self.move_on(&focus, did))
                .and_then(|()| self.p.focused_field().ok_or(End::NextUnreadable));
            match next {
                Ok(field) => {
                    did = self.visit(&field);
                    focus = field.focus;
                }
                Err(end) => break end,
            }
        };
        CardReport {
            filled: self.filled,
            left: self.left,
            end,
        }
    }

    /// Types a later field, or passes over it, if everything about it is
    /// right.
    fn visit(&mut self, field: &FocusedField) -> Result<Did, End> {
        let FocusedField {
            focus,
            hints,
            content,
        } = field;
        let place = self.place_of(focus)?;
        let recognised = recognise(focus.kind, focus.dropdown, hints);
        let host = place.frame.host();
        if !self.pick.allows_frame(&host) {
            return Err(End::FrameNotConfirmed {
                host,
                says_only_security_code: recognised == Recognised::MaybeSecurityCode,
            });
        }
        let part = match recognised {
            Recognised::Part(part) => Some(part),
            Recognised::MaybeSecurityCode => Some(CardPart::SecurityCode),
            Recognised::None => None,
        };
        if focus.kind == FieldKind::Other {
            let dropdown = part.filter(|part| focus.dropdown && !self.is_done(*part));
            return self.pass_over(dropdown.map(|part| (part, Why::Dropdown)));
        }
        let part = part.ok_or(End::OtherField)?;
        if self.is_done(part) {
            return self.pass_over(None);
        }
        if *content != FieldContent::Empty {
            return self.pass_over(Some((part, Why::HasText)));
        }
        self.fill(focus, &place, part, hints)
    }

    fn fill(
        &mut self,
        focus: &FocusedElement,
        place: &CardPlace,
        part: CardPart,
        hints: &FieldHints,
    ) -> Result<Did, End> {
        let guard = CardGuard::new(&self.ctx.app, focus, place);
        guard.check(self.p).map_err(|_| CHANGED)?;
        let value = match value_for(part, self.secret, hints) {
            Ok(value) => value,
            Err(why) => return self.pass_over(Some((part, why))),
        };
        type_card(self.p, &guard, &value, self.settings)
            .map_err(|_| End::Interrupted { inside: Some(part) })?;
        self.filled.push(part);
        self.passed_over = 0;
        Ok(Did::Typed)
    }

    fn pass_over(&mut self, note: Option<(CardPart, Why)>) -> Result<Did, End> {
        self.left.extend(note);
        self.passed_over += 1;
        if self.passed_over > MAX_PASSED_OVER {
            return Err(End::PassedOverTooMany);
        }
        Ok(Did::PassedOver)
    }

    /// Gets the focus into the next element: the page does it by itself, or
    /// Tab does.
    fn move_on(&self, from: &FocusedElement, did: Did) -> Result<(), End> {
        if self.is_finished() {
            return Err(End::Finished);
        }
        // After passing over, nothing was typed, so the page has no reason to
        // move on.
        if did == Did::Typed && self.focus_leaves(from, PAGE_MOVES_ON)? {
            return Ok(());
        }
        self.check_time()?;
        self.check_still_in(from)?;
        self.p.press_tab();
        match self.focus_leaves(from, TAB_ARRIVES)? {
            true => Ok(()),
            false => Err(End::NextUnreadable),
        }
    }

    /// Waits for the focus to be in another element. Payment forms often pass
    /// through nothing, or the frame itself, on the way to the next field, so
    /// those count only when the time is over, and a field only when two looks
    /// in a row show it.
    fn focus_leaves(&self, from: &FocusedElement, limit: Duration) -> Result<bool, End> {
        let start = self.p.now();
        let mut seen = None;
        let focus = loop {
            self.p.sleep(LOOK);
            let focus = self.p.focused_element();
            let field = focus
                .as_ref()
                .filter(|f| f.token != from.token && (f.kind != FieldKind::Other || f.dropdown))
                .map(|f| (f.window_token, f.token));
            let waited = self.p.now().duration_since(start);
            // A field that has just come up gets its second look.
            let over = waited >= limit && (field.is_none() || waited >= limit * 2);
            if over || (field.is_some() && field == seen) {
                break focus;
            }
            seen = field;
        };
        self.check_time()?;
        match focus {
            Some(focus) => Ok(focus.token != from.token),
            None => {
                self.check_app()?;
                Err(End::NextUnreadable)
            }
        }
    }

    /// The last check before Tab: nothing changed since `from` was the focus.
    fn check_still_in(&self, from: &FocusedElement) -> Result<(), End> {
        let focus = self.p.focused_element().ok_or(CHANGED)?;
        let frame = self.place_of(&focus)?.frame.host();
        let same_frame = card_place(from).is_ok_and(|place| place.frame.host() == frame);
        if focus.token != from.token || !same_frame {
            return Err(CHANGED);
        }
        Ok(())
    }

    /// Where an element is, if that is in the app, window, tab and site that
    /// the go started in.
    fn place_of(&self, focus: &FocusedElement) -> Result<CardPlace, End> {
        self.check_app()?;
        let start = &self.ctx.place;
        if focus.window_token != self.ctx.focus.window_token {
            return Err(CHANGED);
        }
        if !focus.in_web_content {
            return Err(End::EndOfForm);
        }
        if focus.page_token.is_some_and(|t| t != start.page_token) {
            return Err(CHANGED);
        }
        let place = card_place(focus).map_err(|refusal| match refusal {
            Refusal::Insecure { host } => End::Insecure { host },
            Refusal::CardFrameBetween { host } => End::FrameBetween { host },
            _ => End::HostUnknown,
        })?;
        if place.tab.host() != start.tab.host() {
            return Err(CHANGED);
        }
        Ok(place)
    }

    fn check_app(&self) -> Result<(), End> {
        let app = &self.ctx.app;
        match self.p.frontmost_app() {
            Some(now) if now.bundle_id == app.bundle_id && now.pid == app.pid => Ok(()),
            _ => Err(CHANGED),
        }
    }

    fn check_time(&self) -> Result<(), End> {
        match within(self.p, self.at, self.at_unix, GO_LIMIT) {
            true => Ok(()),
            false => Err(End::TimedOut),
        }
    }

    /// Whether a field for this part has nothing left to get. A month or a
    /// year alone is enough to leave a field for the whole expiry alone.
    fn is_done(&self, part: CardPart) -> bool {
        self.filled.iter().any(|done| {
            *done == part
                || (part.is_expiry() && *done == CardPart::Expiry)
                || (part == CardPart::Expiry && done.is_expiry())
        })
    }

    /// Every part is typed. Here a month alone isn't an expiry: the year can
    /// come last in the form.
    fn is_finished(&self) -> bool {
        use CardPart::{Expiry, ExpiryMonth, ExpiryYear, Name, Number, SecurityCode, Zip};
        let all = |parts: &[CardPart]| parts.iter().all(|part| self.filled.contains(part));
        all(&[Number, Name, SecurityCode, Zip])
            && (all(&[Expiry]) || all(&[ExpiryMonth, ExpiryYear]))
    }
}

/// Parts, reasons and hashed hosts, never a value.
fn log_report(report: &CardReport) {
    let filled: Vec<&str> = report.filled.iter().map(|part| part.label()).collect();
    let (end, host) = match &report.end {
        End::Finished => ("finished", None),
        End::EndOfForm => ("end of form", None),
        End::OtherField => ("other field", None),
        End::PassedOverTooMany => ("passed over too many", None),
        End::NextUnreadable => ("next field unreadable", None),
        End::FrameNotConfirmed { host, .. } => ("frame not confirmed", Some(host)),
        End::Insecure { host } => ("insecure", Some(host)),
        End::FrameBetween { host } => ("frame between", Some(host)),
        End::HostUnknown => ("host unknown", None),
        End::Interrupted { .. } => ("interrupted", None),
        End::TimedOut => ("timed out", None),
    };
    info!(
        "card fill: filled {filled:?}, not filled {:?}, end: {end} {}",
        report.not_filled(),
        host.map(|h| loghash::host(h)).unwrap_or_default()
    );
}
