//! Acceptance tests for filling payment cards (change fill-credit-cards).
//! Test names start with the scenario ID. All cards are invented.

use std::sync::Mutex;
use std::time::Duration;

use wardenfill_core::card::{
    CardIndex, CardMeta, CardPart, CardReport, CardSecret, End, FieldHints, Why,
};
use wardenfill_core::engine::{Engine, FillOutcome};
use wardenfill_core::matching::LoginMeta;
use wardenfill_core::picker_model::{parse_key_script, KeyScriptPicker, PickerModel};
use wardenfill_core::platform::{
    CardPickerRequest, Picker, PickerAction, PickerChoice, PickerRequest, Platform, Signer,
};
use wardenfill_core::vault::{LoginSecret, Vault, VaultError, VaultIndex, VaultStatus};
use wardenfill_e2e::fixtures::{all_cards, all_secrets, card_fixture, fixture, PASSWORD};
use wardenfill_e2e::memvault::MemVault;
use wardenfill_e2e::sim::{
    other_app, test_engine, RecordingVault, ScriptMode, SimBrowser, SimField, SimPage, SimPicker,
    SimState,
};
use wardenfill_vault::{CliVault, ClientKind};
use zeroize::Zeroizing;

const SHOP: &str = "shop.example.com";
const PAY: &str = "pay.example.net";

fn vault_cards() -> Vec<CardMeta> {
    match MemVault::default().list_all().unwrap().cards {
        CardIndex::Listed(cards) => cards,
        CardIndex::Unsupported { client } => panic!("{client} lists no cards"),
    }
}

fn request(cards: Vec<CardMeta>) -> CardPickerRequest {
    CardPickerRequest {
        tab_host: SHOP.into(),
        cards,
        ..Default::default()
    }
}

/// What the picker returns after these keys.
fn pick(request: &CardPickerRequest, script: &str) -> Option<String> {
    KeyScriptPicker {
        keys: parse_key_script(script).unwrap(),
        confirm_answer: true,
    }
    .pick_card(request)
}

#[test]
fn card_040_one_card_and_return_alone_picks_nothing() {
    let one = request(vec![vault_cards().remove(0)]);
    assert_eq!(pick(&one, "ret"), None);
    assert_eq!(pick(&one, "ret ret"), None);
    assert_eq!(pick(&one, "type:every bs bs bs bs bs ret"), None);

    // Choosing the row, by key, search or click, picks it.
    for script in ["down ret", "type:every ret", "click:0"] {
        assert_eq!(
            pick(&one, script).as_deref(),
            Some("card_everyday"),
            "{script}"
        );
    }

    // The scripted picker follows the same rule.
    let p = SimPicker::preselected();
    assert_eq!(p.pick_card(&one), None);
    assert_eq!(p.last_card_request(), one);
    assert_eq!((p.cards_shown(), p.shown()), (1, 0));
    assert_eq!(
        SimPicker::pick_id("card_everyday")
            .pick_card(&one)
            .as_deref(),
        Some("card_everyday")
    );
    assert_eq!(SimPicker::pick_id("google").pick_card(&one), None);
}

#[test]
fn card_041_rows_and_title_show_name_brand_and_host_only() {
    let mut r = request(vault_cards());
    r.frame_host = Some(PAY.into());
    r.cards[1].brand = Some("Visa".into());
    let m = PickerModel::for_cards(r);

    assert_eq!(m.title(), format!("Fill a card on {SHOP}"));
    assert_eq!(m.notes(), [format!("Payment field from {PAY}")]);
    let rows: Vec<_> = m.rows().iter().map(PickerModel::row_text).collect();
    let expected: Vec<_> = all_cards()
        .enumerate()
        .map(|(i, c)| {
            let brand = if i == 1 { "Visa" } else { "" };
            (c.name.to_string(), brand.to_string())
        })
        .collect();
    assert_eq!(rows, expected);

    // Nothing else of the card is in the model at all.
    let everything = format!("{m:?}");
    for secret in all_secrets() {
        assert!(!everything.contains(secret), "found {secret:?}");
    }
}

#[test]
fn card_103_copy_and_code_shortcuts_do_nothing() {
    let r = request(vault_cards());
    for key in ["cmd1", "cmd2", "cmd3"] {
        assert_eq!(pick(&r, &format!("down {key}")), None, "{key}");
        // The picker stays open, so a Return after it still picks.
        assert_eq!(
            pick(&r, &format!("down {key} ret")).as_deref(),
            Some("card_everyday"),
            "{key}"
        );
    }
}

// ---------- one press ----------

const EVERYDAY: &str = "card_everyday";
const SHOP_URL: &str = "https://shop.example.com/pay";
const PAY_URL: &str = "https://pay.example.net/field";

fn digits() -> &'static str {
    card_fixture(EVERYDAY).digits
}

fn labelled(mut field: SimField, label: &str) -> SimField {
    field.hints.labels = vec![label.into()];
    field
}

/// A text field called "field" with this label.
fn text(label: &str) -> SimField {
    labelled(SimField::text("field"), label)
}

fn password(label: &str) -> SimField {
    labelled(SimField::password("field"), label)
}

/// A page that has only this field, with the focus in it.
fn page(url: &str, field: SimField) -> SimPage {
    SimPage::new(url, vec![field], 0).leaving_to_address_bar()
}

fn shop(field: SimField) -> SimPage {
    page(SHOP_URL, field)
}

/// The shop's page with this field in the payment company's frame.
fn framed(field: SimField) -> SimPage {
    shop(field).in_frame(PAY_URL)
}

fn everyday() -> SimPicker {
    SimPicker::pick_id(EVERYDAY)
}

/// An engine, a vault that records its calls, and a browser.
struct Desk {
    e: Engine,
    v: RecordingVault<MemVault>,
    b: SimBrowser,
}

impl Desk {
    fn new(page: SimPage) -> Self {
        Self {
            e: test_engine(),
            v: RecordingVault::new(MemVault::default()),
            b: SimBrowser::new(page),
        }
    }

    /// The card is picked and typed into the shop's number field.
    fn with_card() -> Self {
        let mut d = Self::new(shop(text("Card number")));
        let out = d.press(&everyday());
        assert!(matches!(out, FillOutcome::Card { .. }), "{out:?}");
        assert_eq!(d.b.value("field"), digits());
        d
    }

    fn press(&mut self, p: &dyn Picker) -> FillOutcome {
        self.e.on_hotkey(&self.b, &self.v, p)
    }

    fn action(&mut self, part: CardPart, p: &dyn Picker) -> FillOutcome {
        self.e.on_card_field(part, &self.b, &self.v, p)
    }

    /// Goes to this page and presses. Returns what the field has then, and
    /// how often the card picker opened.
    fn press_on(&mut self, page: SimPage) -> (String, usize) {
        self.b.navigate(page);
        let p = everyday().confirming(true);
        self.press(&p);
        assert_eq!(p.shown(), 0, "logins were listed");
        (self.b.value("field"), p.cards_shown())
    }

    fn last_notice(&self) -> String {
        self.b.with(|s| s.notices.last().cloned()).expect("notice")
    }
}

/// Nothing typed and no card fetched, with this in the only notice.
fn assert_refused(d: &Desk, out: &FillOutcome, says: &str) {
    assert!(
        matches!(out, FillOutcome::Refused(m) if m.contains(says)),
        "{out:?} doesn't say {says:?}"
    );
    assert_eq!(d.b.typed_total(), "");
    assert_eq!(d.v.card_requests(), Vec::<String>::new());
    assert_eq!(d.b.with(|s| s.notices.len()), 1);
}

fn filled(out: &FillOutcome) -> &[CardPart] {
    match out {
        FillOutcome::Card { report, .. } => &report.filled,
        out => panic!("no card: {out:?}"),
    }
}

/// Picks and confirms, and runs these hooks while the dialogs are open.
struct Slow<'a> {
    inner: SimPicker,
    in_picker: &'a dyn Fn(),
    in_confirm: &'a dyn Fn(),
}

impl Picker for Slow<'_> {
    fn pick(&self, request: &PickerRequest) -> PickerChoice {
        self.inner.pick(request)
    }
    fn pick_card(&self, request: &CardPickerRequest) -> Option<String> {
        (self.in_picker)();
        self.inner.pick_card(request)
    }
    fn confirm(&self, message: &str) -> bool {
        (self.in_confirm)();
        self.inner.confirm(message)
    }
}

#[test]
fn card_001_card_field_lists_cards_only() {
    let mut d = Desk::new(shop(text("Card number")));
    let p = everyday();
    let out = d.press(&p);
    assert_eq!(filled(&out), [CardPart::Number]);
    assert_eq!((p.cards_shown(), p.shown()), (1, 0));
    let r = p.last_card_request();
    assert_eq!(r, request(vault_cards()));
    assert_eq!(d.b.value("field"), digits());
    assert_eq!(d.b.with(|s| s.returns), 0);
    assert_eq!(d.b.with(|s| s.clipboard.clone()), None);
    assert_eq!(d.b.with(|s| s.notices.len()), 1);
    assert!(d.last_notice().starts_with("Filled card number."));
    // A card isn't a login that was used here.
    let recent = format!("{:?}", d.e.recent());
    assert!(!recent.contains(EVERYDAY), "{recent}");
}

#[test]
fn card_002_login_field_lists_and_finds_logins_only() {
    let mut d = Desk::new(SimPage::login("https://shop.example.net/", 0));
    let p = SimPicker::escape();
    assert_eq!(d.press(&p), FillOutcome::Cancelled);
    assert_eq!((p.shown(), p.cards_shown()), (1, 0));
    let r = p.last_request();
    for card in all_cards() {
        assert!(r.find(card.key).is_none(), "{}", card.key);
        // The search looks in the same rows.
        let mut m = PickerModel::new(r.clone());
        for c in card.name.chars() {
            m.key(wardenfill_core::picker_model::Key::Char(c));
        }
        assert!(m.rows().is_empty(), "{:?}", m.rows());
    }
}

#[test]
fn card_013_other_fields_and_native_apps_behave_as_before() {
    for field in [
        text("Library card number"),
        text("Number"),
        text("Name"),
        text("Expiry date"),
        password("Security code"),
    ] {
        let label = field.hints.labels[0].clone();
        let mut d = Desk::new(shop(field));
        let p = SimPicker::escape();
        assert_eq!(d.press(&p), FillOutcome::Cancelled);
        assert_eq!((p.shown(), p.cards_shown()), (1, 0), "{label}");
    }

    let mut native = shop(text("Card number"));
    native.native = true;
    let mut d = Desk::new(native);
    d.b = d.b.with_app("com.tinyspeck.slackmacgap", "Slack");
    let p = SimPicker::escape();
    assert_eq!(d.press(&p), FillOutcome::Cancelled);
    assert_eq!((p.shown(), p.cards_shown()), (1, 0));
}

/// Fills the bank's login, which has a one-time code.
fn bank_login() -> Desk {
    let mut d = Desk::new(SimPage::login("https://bank.com/login", 0));
    let out = d.press(&SimPicker::pick_id("bank"));
    assert!(matches!(out, FillOutcome::Filled { .. }), "{out:?}");
    d
}

fn otp(label: &str) -> SimField {
    labelled(SimField::otp("field"), label)
}

#[test]
fn card_020_security_code_without_a_card_is_a_one_time_code() {
    let mut d = bank_login();
    d.b.navigate(page("https://bank.com/code", otp("Security code")));
    let p = SimPicker::escape();
    let out = d.press(&p);
    assert_eq!(out, FillOutcome::CodeFilled { id: "bank".into() });
    assert_eq!(d.b.value("field").len(), 6);
    assert_eq!((p.shown(), p.cards_shown()), (0, 0));
}

#[test]
fn card_021_security_code_with_a_remembered_card() {
    let mut d = bank_login();
    d.b.navigate(page("https://bank.com/pay", text("Card number")));
    d.press(&everyday());
    let on_page = page("https://bank.com/pay", otp("Security code"));
    assert_eq!(d.press_on(on_page.clone()), ("917".into(), 0));

    // In a frame that nobody confirmed, it could be a bank's texted code.
    let typed = d.b.typed_total();
    d.b.navigate(on_page.in_frame(PAY_URL));
    let p = everyday().confirming(true);
    let out = d.press(&p);
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains("Filling into another site's frame is off")),
        "{out:?}"
    );
    assert_eq!(d.b.typed_total(), typed);
    assert!(p.confirms.borrow().is_empty());

    // Once confirmed, for another field, it is the card's.
    let frame = |f| page("https://bank.com/pay", f).in_frame(PAY_URL);
    assert_eq!(d.press_on(frame(text("Card number"))), (digits().into(), 0));
    assert_eq!(d.press_on(frame(otp("Security code"))), ("917".into(), 0));
}

#[test]
fn card_023_a_one_time_code_stays_one_while_a_card_is_remembered() {
    for label in ["One-time security code", TEXTED_CODE] {
        let mut d = bank_login();
        d.b.navigate(page("https://bank.com/pay", text("Card number")));
        d.press(&everyday());
        d.b.navigate(page("https://bank.com/code", otp(label)));
        let p = everyday();
        let out = d.press(&p);
        assert_eq!(out, FillOutcome::CodeFilled { id: "bank".into() });
        assert_eq!(d.b.value("field").len(), 6, "{label}");
        assert_eq!((p.shown(), p.cards_shown()), (0, 0));
    }
}

#[test]
fn card_022_a_clear_card_code_never_gets_a_one_time_code() {
    for label in ["CVC", "Security code"] {
        let mut d = bank_login();
        // The login fill put a code on the clipboard; only later calls count.
        d.v.calls.borrow_mut().clear();
        let mut field = otp(label);
        field.hints.dom_id = Some("cvc".into());
        d.b.navigate(page("https://bank.com/pay", field));
        let p = everyday();
        let out = d.press(&p);
        assert_eq!(filled(&out), [CardPart::SecurityCode]);
        assert_eq!((p.shown(), p.cards_shown()), (0, 1), "{label}");
        assert_eq!(d.b.value("field"), "917");
        assert!(!d.v.calls().iter().any(|c| c.starts_with("totp")));
    }
}

#[test]
fn card_030_action_fills_each_part_in_an_unrecognised_field() {
    for (part, value) in [
        (CardPart::Number, digits()),
        (CardPart::Name, "wfcard-Alice Everyday"),
        (CardPart::Expiry, "03/29"),
        (CardPart::ExpiryMonth, "03"),
        (CardPart::ExpiryYear, "29"),
        (CardPart::SecurityCode, "917"),
    ] {
        let mut d = Desk::new(shop(text("Field 7")));
        let p = everyday();
        let out = d.action(part, &p);
        assert_eq!(filled(&out), [part]);
        assert_eq!(d.b.value("field"), value, "{part:?}");
        assert_eq!((p.shown(), p.cards_shown()), (0, 1));
    }

    // What the user says beats what the page says.
    let mut d = Desk::new(shop(text("Card number")));
    d.action(CardPart::Expiry, &everyday());
    assert_eq!(d.b.value("field"), "03/29");
}

#[test]
fn card_031_action_in_a_foreign_frame_asks_the_same() {
    let mut d = Desk::new(framed(text("")));
    let p = everyday().confirming(true);
    let out = d.action(CardPart::Expiry, &p);
    assert_eq!(filled(&out), [CardPart::Expiry]);
    assert_eq!(p.last_card_request().frame_host.as_deref(), Some(PAY));
    assert_eq!(p.confirms.borrow().len(), 1);
    assert_eq!(d.b.value("field"), "03/29");

    let mut d = Desk::new(framed(text("")));
    let p = everyday().confirming(false);
    assert_eq!(d.action(CardPart::Expiry, &p), FillOutcome::Cancelled);
    assert_eq!(d.b.typed_total(), "");
    assert!(d.v.card_requests().is_empty());
}

#[test]
fn card_032_action_in_a_password_field_and_in_a_native_app() {
    let mut d = Desk::new(shop(password("Password")));
    let p = everyday();
    let out = d.action(CardPart::Number, &p);
    assert_refused(&d, &out, "password field");
    assert_eq!(p.cards_shown(), 0);
    let out = d.action(CardPart::SecurityCode, &p);
    assert_eq!(filled(&out), [CardPart::SecurityCode]);
    assert_eq!(d.b.value("field"), "917");

    let mut d = Desk::new(SimPage::native_login(0));
    d.b = d.b.with_app("com.tinyspeck.slackmacgap", "Slack");
    d.v.inner.unlocked.set(false);
    let out = d.action(CardPart::Number, &p);
    assert_refused(&d, &out, "browsers only");
    assert!(!d.v.inner.unlocked.get(), "no unlock for nothing");

    // The address bar isn't a card field either.
    let mut chrome = shop(text("Card number"));
    chrome.focus_in_chrome = true;
    let mut d = Desk::new(chrome);
    let out = d.action(CardPart::Number, &p);
    assert_refused(&d, &out, "Click into the card field");
}

#[test]
fn card_043_picker_again_after_two_minutes_from_the_pick() {
    let cvc = || shop(text("CVC"));
    let mut d = Desk::with_card();
    d.b.advance(Duration::from_secs(90));
    assert_eq!(d.press_on(cvc()), ("917".into(), 0));
    // The fill after 90 seconds didn't start the time again.
    d.b.advance(Duration::from_secs(31));
    assert_eq!(d.press_on(cvc()), ("917".into(), 1));

    // The time starts when the picker closes, not when it opens.
    let mut d = Desk::new(shop(text("Card number")));
    let b = &d.b;
    let p = Slow {
        inner: everyday(),
        in_picker: &|| b.advance(Duration::from_secs(300)),
        in_confirm: &|| {},
    };
    let out = d.e.on_hotkey(b, &d.v, &p);
    assert_eq!(filled(&out), [CardPart::Number]);
    d.b.advance(Duration::from_secs(110));
    assert_eq!(d.press_on(cvc()), ("917".into(), 0));

    // It runs out while the confirm is open: nothing is typed or fetched.
    let mut d = Desk::new(framed(text("Card number")));
    let b = &d.b;
    let p = Slow {
        inner: everyday().confirming(true),
        in_picker: &|| {},
        in_confirm: &|| b.advance(Duration::from_secs(121)),
    };
    let out = d.e.on_hotkey(b, &d.v, &p);
    assert_refused(&d, &out, "Press the hotkey again");
    assert_eq!(d.press_on(cvc()), ("917".into(), 1));
}

#[test]
fn card_044_forgotten_on_lock_and_sleep() {
    let cvc = || shop(text("CVC"));
    let mut d = Desk::with_card();
    d.e.lock(&d.v).unwrap();
    assert_eq!(d.press_on(cvc()), ("917".into(), 1));

    // The vault locked itself.
    let mut d = Desk::with_card();
    d.v.inner.unlocked.set(false);
    assert_eq!(d.press_on(cvc()), ("917".into(), 1));

    // Sleep or screen lock with locking on sleep turned off.
    let mut d = Desk::with_card();
    d.e.forget_card();
    assert_eq!(d.press_on(cvc()), ("917".into(), 1));
    assert!(!d.v.calls().iter().any(|c| c == "unlock"));

    // A sleep that nobody told us about: only the wall clock ran on.
    let mut d = Desk::with_card();
    d.b.asleep(Duration::from_secs(119));
    assert_eq!(d.press_on(cvc()), ("917".into(), 0));
    d.b.asleep(Duration::from_secs(1));
    assert_eq!(d.press_on(cvc()), ("917".into(), 1));

    // A wall clock that was set back.
    let mut d = Desk::with_card();
    d.b.with(|s| s.wall_clock_ahead = -1);
    assert_eq!(d.press_on(cvc()), ("917".into(), 1));
}

#[test]
fn card_045_another_tab_host_forgets_the_card() {
    // A host below the shop's is another one.
    let mut d = Desk::with_card();
    let other = page("https://pay.shop.example.com/", text("CVC"));
    assert_eq!(d.press_on(other), ("917".into(), 1));

    // There and back, with any kind of press in between.
    let mut native = SimPage::native_login(0);
    native.fields.truncate(1);
    let mut address_bar = shop(text("CVC"));
    address_bar.focus_in_chrome = true;
    for between in [
        SimPage::login("https://accounts.google.com/", 0),
        native,
        address_bar,
    ] {
        let mut d = Desk::with_card();
        d.b.navigate(between);
        d.press(&SimPicker::escape());
        assert_eq!(d.press_on(shop(text("CVC"))), ("917".into(), 1));
    }

    // Also in an app that isn't supported.
    let mut d = Desk::with_card();
    let browser = d.b.with(|s| s.app.replace(other_app("Notes")));
    d.press(&SimPicker::escape());
    d.b.with(|s| s.app = browser);
    assert_eq!(d.press_on(shop(text("CVC"))), ("917".into(), 1));

    // A new frame keeps the pick, also one that no card may go into.
    let mut d = Desk::with_card();
    d.b.navigate(shop(text("CVC")).in_frame("http://pay.example.net/"));
    let out = d.press(&everyday());
    assert!(matches!(out, FillOutcome::Refused(_)), "{out:?}");
    assert_eq!(d.press_on(framed(text("CVC"))), ("917".into(), 0));
    assert_eq!(d.press_on(shop(text("CVC"))), ("917".into(), 0));
}

#[test]
fn card_050_foreign_frame_is_confirmed_by_name() {
    let mut d = Desk::new(framed(text("Card number")));
    let p = everyday().confirming(true);
    let out = d.press(&p);
    assert_eq!(filled(&out), [CardPart::Number]);
    assert_eq!(
        *p.confirms.borrow(),
        [format!(
            "{SHOP} shows a payment field from {PAY}. Type 'Everyday card' into fields from {PAY}?"
        )]
    );
    assert_eq!(p.last_card_request().tab_host, SHOP);
    assert_eq!(p.last_card_request().frame_host.as_deref(), Some(PAY));

    // The next field from there needs neither, one from a third site does.
    d.b.navigate(framed(text("CVC")));
    let p = everyday().confirming(true);
    d.press(&p);
    assert_eq!(d.b.value("field"), "917");
    assert_eq!((p.cards_shown(), p.confirms.borrow().len()), (0, 0));
    d.b.navigate(shop(text("CVC")).in_frame("https://cards.example.org/"));
    d.press(&p);
    assert_eq!(d.b.value("field"), "917");
    assert_eq!((p.cards_shown(), p.confirms.borrow().len()), (0, 1));
    assert!(p.confirms.borrow()[0].contains("cards.example.org"));
}

#[test]
fn card_051_cancel_fetches_nothing_and_forgets_the_card() {
    let mut d = Desk::new(framed(text("Card number")));
    let p = everyday().confirming(false);
    assert_eq!(d.press(&p), FillOutcome::Cancelled);
    assert_eq!(p.confirms.borrow().len(), 1);
    assert_eq!(d.b.typed_total(), "");
    assert!(d.v.card_requests().is_empty());
    assert_eq!(d.press_on(shop(text("CVC"))), ("917".into(), 1));

    // The pick of an earlier press is forgotten too.
    let mut d = Desk::with_card();
    d.b.navigate(framed(text("CVC")));
    let p = everyday().confirming(false);
    assert_eq!(d.press(&p), FillOutcome::Cancelled);
    assert_eq!((p.cards_shown(), p.confirms.borrow().len()), (0, 1));
    assert_eq!(d.b.value("field"), "");
    assert_eq!(d.v.card_requests().len(), 1);
    assert_eq!(d.press_on(shop(text("CVC"))), ("917".into(), 1));

    // So is closing the picker.
    let mut d = Desk::new(shop(text("Card number")));
    assert_eq!(d.press(&SimPicker::escape()), FillOutcome::Cancelled);
    assert!(d.v.card_requests().is_empty());
}

#[test]
fn card_052_a_host_that_cannot_be_read_gets_nothing() {
    type Break = fn(&mut SimState);
    let cases: [Break; 4] = [
        |s| s.ax_url_available = false,
        |s| s.tab_url_available = false,
        |s| s.reaches_window = false,
        |s| s.page.frame_url = Some("about:blank".into()),
    ];
    for (i, spoil) in cases.into_iter().enumerate() {
        let mut d = Desk::new(framed(text("Card number")));
        d.b.with(spoil);
        let p = everyday().confirming(true);
        let out = d.press(&p);
        assert_refused(&d, &out, "Couldn't tell which site");
        assert_eq!(p.cards_shown(), 0, "case {i}");

        // Nor does it use a card that was picked before.
        let mut d = Desk::with_card();
        d.b.navigate(framed(text("CVC")));
        d.b.with(spoil);
        d.press(&p);
        assert_eq!(d.b.value("field"), "", "case {i}");
    }
}

#[test]
fn card_053_sources_that_disagree_and_a_single_source() {
    let mut d = Desk::new(shop(text("Card number")));
    d.b.with(|s| s.script = ScriptMode::Url("https://evil.example/".into()));
    let p = everyday().confirming(true);
    let out = d.press(&p);
    assert_refused(&d, &out, "two different sites");
    assert_eq!(p.cards_shown(), 0);

    // One source: a confirm more, and the pick isn't remembered.
    let mut d = Desk::new(shop(text("Card number")));
    d.b.with(|s| s.script = ScriptMode::Denied);
    let p = everyday().confirming(false);
    assert_eq!(d.press(&p), FillOutcome::Cancelled);
    assert!(p.confirms.borrow()[0].contains("couldn't be confirmed"));
    let notes = p.last_card_request().notes;
    assert_eq!(notes[0], "Site not confirmed");
    assert!(notes[1].contains("Automation for Orion"), "{notes:?}");
    assert!(d.v.card_requests().is_empty());
    for _ in 0..2 {
        assert_eq!(d.press_on(shop(text("Card number"))), (digits().into(), 1));
    }

    // It doesn't reuse a pick either, or the frame confirmed for that pick,
    // and it leaves none behind.
    let mut d = Desk::new(framed(text("Card number")));
    d.press(&everyday().confirming(true));
    d.b.with(|s| s.script = ScriptMode::Unavailable);
    d.b.navigate(framed(text("CVC")));
    let p = everyday().confirming(true);
    d.press(&p);
    assert_eq!(d.b.value("field"), "917");
    assert_eq!(p.cards_shown(), 1);
    let confirms = p.confirms.borrow().clone();
    assert_eq!(confirms.len(), 2, "{confirms:?}");
    assert!(confirms[0].contains(PAY));
    d.b.with(|s| s.script = ScriptMode::SameAsPage);
    assert_eq!(d.press_on(framed(text("CVC"))), ("917".into(), 1));
}

#[test]
fn card_054_a_login_in_that_frame_is_still_refused() {
    let mut d = Desk::new(framed(password("Password")));
    let p = everyday().confirming(true);
    let out = d.press(&p);
    assert_refused(&d, &out, "embedded in");

    // Also right after a card went into the same frame.
    d.press_on(framed(text("Card number")));
    d.b.navigate(framed(password("Password")));
    let out = d.press(&p);
    assert!(
        matches!(out, FillOutcome::Refused(ref m) if m.contains(PAY) && m.contains(SHOP)),
        "{out:?}"
    );
    assert_eq!(d.b.value("field"), "");
    assert_eq!((p.shown(), p.cards_shown()), (0, 0));
}

#[test]
fn card_055_a_frame_from_a_third_site_in_between() {
    let mut d =
        Desk::new(framed(text("Card number")).with_frame_between(Some("https://ads.example.org/")));
    let p = everyday().confirming(true);
    let out = d.press(&p);
    assert_refused(&d, &out, "ads.example.org");
    assert_eq!(p.cards_shown(), 0);

    let mut d = Desk::new(framed(text("Card number")).with_frame_between(None));
    let out = d.press(&p);
    assert_refused(&d, &out, "Couldn't tell which site");
}

#[test]
fn card_060_insecure_pages_and_frames() {
    let number = || text("Card number");
    for (page, host) in [
        (page("http://router.lan/", number()), "router.lan"),
        (page("http://shop.example.com/", number()), SHOP),
        (shop(number()).in_frame("http://pay.example.net/"), PAY),
        (
            page("http://shop.example.com/", number()).in_frame(PAY_URL),
            SHOP,
        ),
    ] {
        let mut d = Desk::new(page);
        d.e.settings.http_allowlist = vec!["router.lan".into()];
        let p = everyday().confirming(true);
        let out = d.press(&p);
        assert_refused(&d, &out, host);
        assert_eq!((p.shown(), p.cards_shown()), (0, 0));
    }

    // A login on the allowlisted host still fills.
    let mut d = Desk::new(SimPage::login("http://router.lan/", 0));
    d.e.settings.http_allowlist = vec!["router.lan".into()];
    let out = d.press(&SimPicker::preselected());
    assert!(matches!(out, FillOutcome::Filled { .. }), "{out:?}");
    assert_eq!(
        Some(d.b.value("password").as_str()),
        fixture("router").password
    );
}

#[test]
fn card_061_loopback_is_allowed() {
    for url in ["http://localhost:8765/pay", "http://127.0.0.1:8765/pay"] {
        let mut d = Desk::new(page(url, text("Card number")));
        let out = d.press(&everyday());
        assert_eq!(filled(&out), [CardPart::Number], "{url}");
        assert_eq!(d.b.value("field"), digits());
    }
}

#[test]
fn card_072_a_dropdown_is_left_to_the_user() {
    let month = || labelled(SimField::select("field"), "Expiration month");
    let mut d = Desk::new(shop(month()));
    let before = d.b.now();
    let p = everyday();
    let out = d.press(&p);
    assert_refused(&d, &out, "The expiry month is a dropdown");
    assert!(!d.last_notice().contains("03"));
    assert_eq!((p.shown(), p.cards_shown()), (0, 0));
    assert_eq!(d.b.now(), before, "the notice comes at once");

    // The same with a remembered card, which stays.
    let mut d = Desk::with_card();
    d.b.navigate(shop(month()));
    let out = d.press(&p);
    assert!(matches!(out, FillOutcome::Refused(_)), "{out:?}");
    assert_eq!(d.v.card_requests().len(), 1);
    assert_eq!(d.press_on(shop(text("CVC"))), ("917".into(), 0));

    // And with the action, also if nothing says what the dropdown is for.
    let mut d = Desk::new(shop(SimField::select("field")));
    let out = d.action(CardPart::ExpiryYear, &p);
    assert_refused(&d, &out, "The expiry year is a dropdown");
}

#[test]
fn card_090_a_change_inside_the_field_stops_the_typing() {
    type Change = fn(&mut SimState);
    let changes: [Change; 5] = [
        |s| {
            s.page.fields.push(SimField::text("search"));
            s.page.focus = Some(1);
        },
        |s| s.page.focus = None,
        |s| s.window_token = 2,
        |s| s.tab_token = 2,
        |s| s.app = Some(other_app("Messages")),
    ];
    for (i, change) in changes.into_iter().enumerate() {
        // At the start, and right before the last of the 16 digits.
        for typed in [8, 15] {
            let mut d = Desk::new(shop(text("Card number")));
            d.b.after_chars(typed, change);
            let out = d.press(&everyday());
            assert_eq!(filled(&out), [], "change {i}");
            assert_eq!(d.b.typed_total(), digits()[..typed], "change {i}");
            assert_eq!(d.b.value("field"), digits()[..typed]);
            assert!(d.last_notice().contains("in the middle of the card number"));
            assert_eq!(d.b.with(|s| (s.tabs, s.returns)), (0, 0));
        }
    }

    // The focus moved while the picker was open.
    let mut d = Desk::new(shop(text("Card number")));
    let b = &d.b;
    let p = Slow {
        inner: everyday(),
        in_picker: &|| b.with(|s| s.page.focus = None),
        in_confirm: &|| {},
    };
    let out = d.e.on_hotkey(b, &d.v, &p);
    assert_eq!(filled(&out), []);
    assert_eq!(d.b.typed_total(), "");
    assert_eq!(
        d.last_notice(),
        "Nothing was filled. Stopped: focus changed."
    );
}

#[test]
fn card_091_either_host_changing_stops_the_typing() {
    type Change = fn(&mut SimState);
    let changes: [Change; 5] = [
        |s| s.page.url = "https://evil.example/".into(),
        |s| s.page.frame_url = Some("https://evil.example/".into()),
        |s| s.tab_url_available = false,
        |s| s.ax_url_available = false,
        |s| s.reaches_window = false,
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let mut d = Desk::new(framed(text("Card number")));
        d.b.after_chars(8, change);
        let out = d.press(&everyday().confirming(true));
        assert_eq!(filled(&out), [], "change {i}");
        assert_eq!(d.b.typed_total(), digits()[..8], "change {i}");
    }
}

#[test]
fn card_093_unknown_or_changed_signature_is_refused() {
    let p = everyday().confirming(true);
    for (signer, says) in [
        (Signer::Unsigned, "isn't signed by an identified developer"),
        (Signer::Team("OTHER".into()), "is now signed by"),
    ] {
        let mut d = Desk::new(shop(text("Card number")));
        d.b.with(|s| s.signer = signer);
        let out = d.press(&p);
        assert_refused(&d, &out, says);
    }
    assert_eq!(p.cards_shown(), 0);

    // The first fill into a browser asks, for cards too.
    let mut d = Desk::new(shop(text("Card number")));
    d.e.set_pins(Default::default());
    let out = d.press(&everyday().confirming(false));
    assert_eq!(out, FillOutcome::Cancelled);
    assert!(d.v.card_requests().is_empty());
    d.press(&p);
    assert_eq!(d.b.value("field"), digits());
    assert!(d.e.take_pins_changed());
}

#[test]
fn card_101_only_the_picked_card_is_fetched_once_and_late() {
    let mut d = Desk::new(framed(text("Card number")));
    let v = &d.v;
    let not_yet = || assert!(v.card_requests().is_empty(), "fetched too early");
    let p = Slow {
        inner: everyday().confirming(true),
        in_picker: &not_yet,
        in_confirm: &not_yet,
    };
    let out = d.e.on_hotkey(&d.b, v, &p);
    assert_eq!(filled(&out), [CardPart::Number]);
    assert_eq!(d.v.card_requests(), [EVERYDAY]);
    assert!(d.v.secret_requests().is_empty());

    // An ID that isn't one of the cards isn't fetched at all.
    struct Wrong;
    impl Picker for Wrong {
        fn pick(&self, _: &PickerRequest) -> PickerChoice {
            PickerChoice::Item {
                id: "google".into(),
                action: PickerAction::Fill,
            }
        }
        fn pick_card(&self, _: &CardPickerRequest) -> Option<String> {
            Some("google".into())
        }
        fn confirm(&self, _: &str) -> bool {
            true
        }
    }
    let mut d = Desk::new(shop(text("Card number")));
    let out = d.press(&Wrong);
    assert!(matches!(out, FillOutcome::Failed(_)), "{out:?}");
    assert!(d.v.card_requests().is_empty() && d.v.secret_requests().is_empty());
}

#[test]
fn card_086_a_part_that_the_card_lacks_is_named() {
    let mut d = Desk::new(shop(text("CVC")));
    let out = d.press(&SimPicker::pick_id("card_work"));
    let FillOutcome::Card { report, .. } = out else {
        panic!("{out:?}")
    };
    assert_eq!(report.left, [(CardPart::SecurityCode, Why::Missing)]);
    assert_eq!(d.b.typed_total(), "");
    assert_eq!(
        d.last_notice(),
        "Nothing was filled. By hand: security code (this card has none)."
    );
}

/// The fixture logins, with these cards.
struct OtherCards(MemVault, CardIndex);

impl Vault for OtherCards {
    fn status(&self) -> Result<VaultStatus, VaultError> {
        self.0.status()
    }
    fn unlock(&self) -> Result<(), VaultError> {
        self.0.unlock()
    }
    fn lock(&self) -> Result<(), VaultError> {
        self.0.lock()
    }
    fn sync(&self) -> Result<(), VaultError> {
        self.0.sync()
    }
    fn list(&self) -> Result<Vec<LoginMeta>, VaultError> {
        self.0.list()
    }
    fn list_all(&self) -> Result<VaultIndex, VaultError> {
        Ok(VaultIndex {
            logins: self.list()?,
            cards: self.1.clone(),
        })
    }
    fn secret(&self, id: &str) -> Result<LoginSecret, VaultError> {
        self.0.secret(id)
    }
    fn totp(&self, id: &str) -> Result<Zeroizing<String>, VaultError> {
        self.0.totp(id)
    }
}

/// The card request that a press shows with this vault, and its outcome.
fn press_with(cards: CardIndex) -> (CardPickerRequest, FillOutcome) {
    let v = OtherCards(MemVault::default(), cards);
    let b = SimBrowser::new(shop(text("Card number")));
    let p = everyday();
    let out = test_engine().on_hotkey(&b, &v, &p);
    assert_eq!(p.shown(), 0, "logins were listed");
    assert_eq!(b.typed_total(), "");
    (p.last_card_request(), out)
}

#[test]
fn card_111_a_client_without_cards_is_named() {
    let (r, out) = press_with(CardIndex::Unsupported {
        client: "oldclient".into(),
    });
    assert_eq!(out, FillOutcome::Cancelled);
    assert!(r.cards.is_empty());
    assert_eq!(r.empty_text(), "oldclient can't list or read card entries");

    // It lists them, but can't read one: the default `Vault::card`.
    let (_, out) = press_with(CardIndex::Listed(vault_cards()));
    assert!(
        matches!(out, FillOutcome::Failed(ref m) if m.contains("can't list or read card entries")),
        "{out:?}"
    );
}

#[test]
fn card_112_no_cards_in_the_vault() {
    let (r, out) = press_with(CardIndex::Listed(Vec::new()));
    assert_eq!(out, FillOutcome::Cancelled);
    assert!(r.cards.is_empty());
    assert_eq!(r.empty_text(), "No cards in the vault");
}

#[test]
fn card_133_a_zip_field_is_filled_only_with_a_remembered_card() {
    let mut d = Desk::new(shop(text("ZIP code")));
    let p = SimPicker::escape();
    assert_eq!(d.press(&p), FillOutcome::Cancelled);
    assert_eq!((p.shown(), p.cards_shown()), (1, 0));

    let mut d = Desk::with_card();
    assert_eq!(d.press_on(shop(text("ZIP code"))), ("00501".into(), 0));

    // A shipping ZIP isn't a card's, and after two minutes neither is this.
    let mut shipping = text("ZIP code");
    shipping.hints = FieldHints {
        groups: vec!["Shipping address".into()],
        ..shipping.hints
    };
    for (field, wait) in [(shipping, 0), (text("ZIP code"), 120)] {
        d.b.advance(Duration::from_secs(wait));
        d.b.navigate(shop(field));
        let p = SimPicker::escape();
        assert_eq!(d.press(&p), FillOutcome::Cancelled);
        assert_eq!((p.shown(), p.cards_shown()), (1, 0));
    }
}

// ---------- the go: one pick fills the card fields that follow ----------

use CardPart::{Expiry, ExpiryMonth, ExpiryYear, Name, Number, SecurityCode, Zip};

const PARTS: [CardPart; 7] = [
    Number,
    Name,
    Expiry,
    ExpiryMonth,
    ExpiryYear,
    SecurityCode,
    Zip,
];

/// The page's field for this part. Its name says what it is for, so
/// `check_go` knows what may be in it.
fn field(part: CardPart) -> SimField {
    let label = match part {
        Number => "Card number",
        Name => "Name on card",
        Expiry => "Card expiry",
        ExpiryMonth => "Expiry month",
        ExpiryYear => "Expiry year",
        SecurityCode => "CVC",
        Zip => "ZIP code",
    };
    labelled(SimField::text(part.label()), label)
}

fn fields(parts: &[CardPart]) -> Vec<SimField> {
    parts.iter().copied().map(field).collect()
}

/// The shop's page with these fields and the focus in the first.
fn form(fields: Vec<SimField>) -> SimPage {
    SimPage::new(SHOP_URL, fields, 0).leaving_to_address_bar()
}

fn month_and_year_dropdowns() -> [SimField; 2] {
    [
        labelled(SimField::select("month"), "Expiry month"),
        labelled(SimField::select("year"), "Expiry year"),
    ]
}

/// What the field of this part gets from the card.
fn value_of(card: &str, part: CardPart) -> String {
    let c = card_fixture(card);
    let month = || format!("{:0>2}", c.exp_month.unwrap());
    let year = || {
        let year = c.exp_year.unwrap();
        year[year.len() - 2..].to_string()
    };
    match part {
        Number => c.digits.into(),
        Name => c.cardholder.unwrap().into(),
        Expiry => format!("{}/{}", month(), year()),
        ExpiryMonth => month(),
        ExpiryYear => year(),
        SecurityCode => c.code.unwrap_or_default().into(),
        Zip => c.zip.unwrap_or_default().into(),
    }
}

/// Looks at every field of the page: each has what was there before, or the
/// card's value for the part that its name says. Only the part that the typing
/// stopped in may have the start of its value. Returns the filled parts.
fn check_fields(d: &Desk, card: &str, inside: Option<CardPart>) -> Vec<CardPart> {
    let mut full = Vec::new();
    for f in d.b.with(|s| s.page.fields.clone()) {
        if f.value == f.initial {
            continue;
        }
        let part = PARTS
            .into_iter()
            .find(|part| part.label() == f.name)
            .unwrap_or_else(|| panic!("{:?} was typed into {:?}", f.value, f.name));
        let mut value = value_of(card, part);
        if part == ExpiryYear && f.hints.placeholder.as_deref() == Some("YYYY") {
            value.insert_str(0, "20");
        }
        let shown = match f.formats {
            true => f.value.replace(' ', ""),
            false => f.value,
        };
        if inside == Some(part) && shown != value {
            assert!(value.starts_with(&shown), "{shown:?} in {:?}", f.name);
        } else {
            assert_eq!(shown, value, "in {:?}", f.name);
            full.push(part);
        }
    }
    full.sort();
    full
}

/// Every test of a go ends here: the page has what `check_fields` allows, and
/// the report and the notice say just that.
fn check_go(d: &Desk, out: &FillOutcome) -> CardReport {
    let FillOutcome::Card { id, report } = out else {
        panic!("no card: {out:?}")
    };
    let inside = match report.end {
        End::Interrupted { inside } => inside,
        _ => None,
    };
    let mut said = report.filled.clone();
    said.sort();
    assert_eq!(said, check_fields(d, id, inside));
    assert_eq!(d.last_notice(), report.message());
    assert_eq!(d.b.with(|s| s.returns), 0, "Return was pressed");
    assert_eq!(d.b.with(|s| s.clipboard.clone()), None);
    report.clone()
}

/// Presses on this page, picks the card and says yes to every confirm.
fn go_with(page: SimPage, card: &str) -> (Desk, CardReport) {
    let mut d = Desk::new(page);
    let p = SimPicker::pick_id(card).confirming(true);
    let out = d.press(&p);
    let report = check_go(&d, &out);
    assert_eq!((p.shown(), p.cards_shown()), (0, 1));
    assert_eq!(d.v.card_requests(), [card]);
    assert_eq!(d.b.with(|s| s.notices.len()), 1);
    (d, report)
}

fn go(page: SimPage) -> (Desk, CardReport) {
    go_with(page, EVERYDAY)
}

fn tabs(d: &Desk) -> usize {
    d.b.with(|s| s.tabs)
}

/// The usual form with everything on it.
const ALL: [CardPart; 5] = [Number, Name, Expiry, SecurityCode, Zip];

#[test]
fn card_080_one_pick_fills_the_whole_form() {
    for order in [
        &ALL[..],
        &[Number, Expiry, SecurityCode, Zip, Name],
        &[Number, SecurityCode, Name, Expiry],
        &[Name, Number, ExpiryMonth, ExpiryYear, SecurityCode, Zip],
        // A month alone doesn't end it before the year.
        &[Number, Name, ExpiryMonth, SecurityCode, Zip, ExpiryYear],
        &[Number, Name, SecurityCode, Zip, ExpiryYear, ExpiryMonth],
    ] {
        let mut page = fields(order);
        let complete = order.contains(&Zip);
        if complete {
            page.push(SimField::text("search"));
        }
        let (d, report) = go(form(page));
        assert_eq!(report.filled, order);
        assert_eq!(report.not_filled(), []);
        // It ends at once when all is done, without a Tab out of the form.
        let expected = if complete {
            End::Finished
        } else {
            End::EndOfForm
        };
        assert_eq!(report.end, expected);
        assert_eq!(tabs(&d), order.len() - usize::from(complete));
    }

    // Each field gets the form it asks for.
    let mut year = field(ExpiryYear);
    year.hints.placeholder = Some("YYYY".into());
    let (d, report) = go(form(vec![field(Number), field(ExpiryMonth), year]));
    assert_eq!(report.filled, [Number, ExpiryMonth, ExpiryYear]);
    assert_eq!(d.b.value("expiry year"), "2029");
}

#[test]
fn card_010_month_and_year_under_one_label() {
    let half = |part, placeholder: &str| {
        let mut half = labelled(field(part), "Expiry (month / year)");
        half.hints.placeholder = Some(placeholder.into());
        half
    };
    let (month, year) = (half(ExpiryMonth, "MM"), half(ExpiryYear, "YY"));
    for halves in [[&month, &year], [&year, &month]] {
        let [first, second] = halves.map(SimField::clone);
        let order: Vec<CardPart> = match first.name == month.name {
            true => vec![Number, ExpiryMonth, ExpiryYear, SecurityCode],
            false => vec![Number, ExpiryYear, ExpiryMonth, SecurityCode],
        };
        let mut page = form(vec![field(Number), first, second, field(SecurityCode)]);
        // The press in the number field, then in the first half.
        for (focus, filled) in [(0, &order[..]), (1, &order[1..])] {
            page.focus = Some(focus);
            let (d, report) = go(page.clone());
            assert_eq!(report.filled, filled);
            assert_eq!(report.not_filled(), []);
            for part in [ExpiryMonth, ExpiryYear] {
                assert_eq!(d.b.value(part.label()), value_of(EVERYDAY, part));
            }
            if focus == 1 {
                assert_eq!(d.b.value(Number.label()), "");
            }
        }
    }
}

#[test]
fn card_081_a_page_that_moves_the_focus_by_itself() {
    let ms = Duration::from_millis;
    let moving = |f: fn(SimField, usize, Duration) -> SimField, delay| -> Vec<SimField> {
        ALL.iter()
            .map(|part| {
                f(
                    field(*part),
                    value_of(EVERYDAY, *part).chars().count(),
                    delay,
                )
            })
            .collect()
    };
    for delay in [0, 1, 40, 200, 380] {
        for f in [SimField::moving_on, SimField::moving_on_through_nothing] {
            let (d, report) = go(form(moving(f, ms(delay))));
            assert_eq!(report.filled, ALL, "after {delay} ms");
            assert_eq!(report.end, End::Finished);
            assert_eq!(tabs(&d), 0, "after {delay} ms");
        }
    }

    // Some fields do it, others need the Tab.
    let mut mixed = moving(SimField::moving_on, ms(100));
    mixed[1] = field(Name);
    let (d, report) = go(form(mixed));
    assert_eq!(report.filled, ALL);
    assert_eq!(tabs(&d), 1);
}

#[test]
fn card_082_one_frame_per_field() {
    let framed_field = |part: &CardPart| field(*part).framed(PAY_URL);
    let by_tab: Vec<SimField> = ALL.iter().map(framed_field).collect();
    let by_page = ALL
        .iter()
        .map(|part| {
            let chars = value_of(EVERYDAY, *part).chars().count();
            framed_field(part).moving_on_through_nothing(chars, Duration::from_millis(120))
        })
        .collect();
    for (page, tabbed) in [(by_tab, 4), (by_page, 0)] {
        let mut d = Desk::new(form(page));
        let p = everyday().confirming(true);
        let out = d.press(&p);
        assert_eq!(check_go(&d, &out).filled, ALL);
        assert_eq!((p.cards_shown(), p.confirms.borrow().len()), (1, 1));
        assert_eq!(tabs(&d), tabbed);
    }

    // Fields on the page itself are the shop's own.
    let mut page = fields(&ALL);
    page[0] = field(Number).framed(PAY_URL);
    assert_eq!(go(form(page)).1.filled, ALL);
}

#[test]
fn card_083_fields_before_the_focused_one_stay_empty() {
    let mut page = form(fields(&ALL));
    page.focus = Some(2);
    let (d, report) = go(page);
    assert_eq!(report.filled, [Expiry, SecurityCode, Zip]);
    assert_eq!(report.end, End::EndOfForm);
    assert_eq!(d.b.value("card number"), "");
    assert_eq!(d.b.value("name on card"), "");
}

/// It names a card and a security code, but means a one-time code.
const TEXTED_CODE: &str = "Enter the security code we texted you to confirm your card";

/// Fields that no part of a card goes into.
fn other_fields() -> Vec<SimField> {
    vec![
        labelled(SimField::text("username"), "Username"),
        labelled(SimField::password("password"), "Password"),
        labelled(SimField::otp("otp"), "One-time code"),
        labelled(SimField::otp("texted"), TEXTED_CODE),
        labelled(SimField::text("email"), "E-mail"),
        labelled(SimField::text("search"), "Search"),
        labelled(SimField::text("gift"), "Gift card number"),
        SimField::text("unnamed"),
    ]
}

#[test]
fn card_084_stops_at_any_other_field() {
    for other in other_fields() {
        let name = other.name.clone();
        let (d, report) = go(form(vec![
            field(Number),
            field(Expiry),
            other.clone(),
            field(SecurityCode),
        ]));
        assert_eq!(report.filled, [Number, Expiry], "{name}");
        assert_eq!(report.end, End::OtherField, "{name}");
        assert_eq!(report.left, []);
        assert_eq!(tabs(&d), 2, "no Tab out of {name}");

        // A script puts the focus there right after the number.
        let mut d = Desk::new(form(vec![field(Number), field(Expiry), other]));
        d.b.after_chars(16, |s| s.page.focus = Some(2));
        let out = d.press(&everyday());
        let report = check_go(&d, &out);
        assert_eq!(report.filled, [Number], "{name}");
        assert_eq!(report.end, End::OtherField, "{name}");
        assert_eq!(tabs(&d), 0);
    }
}

#[test]
fn card_085_passes_over_at_most_three_elements() {
    // Expiry dropdowns between the number and the code.
    let [month, year] = month_and_year_dropdowns();
    let help = || SimField::button("help");
    let (_, report) = go(form(vec![
        field(Number),
        help(),
        month,
        year,
        field(SecurityCode),
    ]));
    assert_eq!(report.filled, [Number, SecurityCode]);
    assert_eq!(
        report.left,
        [(ExpiryMonth, Why::Dropdown), (ExpiryYear, Why::Dropdown)]
    );
    assert_eq!(
        report.message(),
        "Filled card number and security code. By hand: expiry date (a dropdown)."
    );

    // A field with text in it keeps that.
    let (d, report) = go(form(vec![
        field(Number),
        field(Name).with_value("Somebody"),
        field(Expiry),
        field(SecurityCode),
        field(Zip),
    ]));
    assert_eq!(report.filled, [Number, Expiry, SecurityCode, Zip]);
    assert_eq!(report.left, [(Name, Why::HasText)]);
    assert_eq!(d.b.value("name on card"), "Somebody");

    // A second field for a part that is done isn't worth a word.
    let (_, report) = go(form(fields(&[Number, Number, Expiry, ExpiryMonth])));
    assert_eq!(report.filled, [Number, Expiry]);
    assert_eq!(report.left, []);

    // Three are fine, and typing starts the count again.
    let mut page = vec![field(Number), help(), help(), help(), field(Expiry)];
    page.extend([help(), help(), help(), field(SecurityCode)]);
    let (_, report) = go(form(page));
    assert_eq!(report.filled, [Number, Expiry, SecurityCode]);

    // At a fourth it stops, without another Tab.
    let mut page = vec![field(Number), help(), help(), help(), help()];
    page.push(field(Expiry));
    let (d, report) = go(form(page));
    assert_eq!(report.filled, [Number]);
    assert_eq!(report.end, End::PassedOverTooMany);
    assert_eq!(tabs(&d), 4);
    assert_eq!(d.b.with(|s| s.page.focus), Some(4));

    // A browser that can't say whether a field is empty.
    let mut d = Desk::new(form(fields(&ALL)));
    d.b.with(|s| s.content_available = false);
    let out = d.press(&everyday());
    let report = check_go(&d, &out);
    assert_eq!(report.filled, [Number]);
    assert_eq!(report.left[0], (Name, Why::HasText));
}

#[test]
fn card_086_a_missing_part_is_left_and_the_go_goes_on() {
    for order in [
        [Number, SecurityCode, Expiry],
        // Also if it is the focused one.
        [SecurityCode, Number, Expiry],
    ] {
        let (_, report) = go_with(form(fields(&order)), "card_work");
        assert_eq!(report.filled, [Number, Expiry]);
        assert_eq!(
            report.message(),
            "Filled card number and expiry date. By hand: security code (this card has none)."
        );
    }
}

#[test]
fn card_087_a_next_field_that_cannot_be_read() {
    let says = "Press the hotkey in the next card field to go on.";
    // It gets the focus, but the browser doesn't show it; the page or Tab
    // got it there. Or Tab doesn't get out of the number.
    let at_once = field(Number).moving_on(16, Duration::ZERO);
    for (number, tabbed) in [
        (field(Number), 1),
        (at_once, 0),
        (field(Number).keeping_tab(), 1),
    ] {
        let (d, report) = go(form(vec![
            number,
            field(Expiry).unreadable(),
            field(SecurityCode),
        ]));
        assert_eq!(report.filled, [Number]);
        assert_eq!(report.end, End::NextUnreadable);
        assert!(d.last_notice().ends_with(says), "{}", d.last_notice());
        assert_eq!(tabs(&d), tabbed);
    }

    // Tab leads out of the page, or nowhere.
    let (d, report) = go(form(fields(&[Number, Expiry])));
    assert_eq!(report.end, End::EndOfForm);
    assert_eq!(
        d.last_notice(),
        "Filled card number and expiry date. Not reached: security code."
    );
    let mut page = form(fields(&[Number, Expiry]));
    page.tab_leaves_page = false;
    assert_eq!(go(page).1.end, End::NextUnreadable);
}

#[test]
fn card_088_digits_only_also_in_a_field_that_formats() {
    let (d, report) = go(form(vec![field(Number).formatting(), field(Expiry)]));
    assert_eq!(report.filled, [Number, Expiry]);
    assert_eq!(d.b.value("card number"), "9999 1234 5678 9012");
    assert_eq!(d.b.typed_total(), format!("{}03/29", digits()));
}

#[test]
fn card_089_a_part_that_tab_jumped_over_is_named() {
    let [month, year] = month_and_year_dropdowns();
    let mut d = Desk::new(form(vec![field(Number), month, year, field(SecurityCode)]));
    d.b.with(|s| s.tab_only_to_text = true);
    let out = d.press(&everyday());
    let report = check_go(&d, &out);
    assert_eq!(report.filled, [Number, SecurityCode]);
    assert_eq!(report.not_filled(), [(Expiry, Why::NotReached)]);
    assert_eq!(
        d.last_notice(),
        "Filled card number and security code. Not reached: expiry date."
    );
}

type Change = fn(&mut SimState);

#[test]
fn card_090_a_change_in_a_later_field_or_between_two_stops_the_go() {
    let changes: [Change; 5] = [
        |s| s.page.focus = Some(2),
        |s| s.page.focus = None,
        |s| s.window_token = 2,
        |s| s.tab_token = 2,
        |s| s.app = Some(other_app("Messages")),
    ];
    let name = value_of(EVERYDAY, Name);
    for (i, change) in changes.into_iter().enumerate() {
        // At the start of the name, and right before its last character.
        for typed in [8, name.len() - 1] {
            let mut d = Desk::new(form(fields(&[Number, Name, Expiry, SecurityCode])));
            d.b.after_chars(16 + typed, change);
            let out = d.press(&everyday());
            let report = check_go(&d, &out);
            assert_eq!(report.filled, [Number], "change {i}");
            assert_eq!(report.end, End::Interrupted { inside: Some(Name) });
            assert_eq!(d.b.typed_total(), digits().to_owned() + &name[..typed]);
            assert_eq!(tabs(&d), 1);
        }
        // Right after the last digit, only the focus may move on.
        if i >= 2 {
            let mut d = Desk::new(form(fields(&[Number, Name])));
            d.b.after_chars(16, change);
            let out = d.press(&everyday());
            let report = check_go(&d, &out);
            assert_eq!(report.filled, [Number]);
            assert_eq!(report.end, End::Interrupted { inside: None }, "change {i}");
            assert_eq!(d.b.typed_total(), digits());
            assert_eq!(tabs(&d), 0);
        }
    }

    // The page moves on right before the last digit: nothing in the next.
    let early = field(Number).moving_on(15, Duration::ZERO);
    let (d, report) = go(form(vec![early, field(Name)]));
    assert_eq!(report.filled, []);
    assert_eq!(d.b.value("card number"), digits()[..15]);
    assert_eq!(d.b.value("name on card"), "");

    // In the middle of a chunk, the rest of the chunk is on its way already,
    // as for logins. The go stops there.
    let early = field(Number).moving_on(6, Duration::ZERO);
    let mut d = Desk::new(form(vec![early, field(Name)]));
    assert_eq!(filled(&d.press(&everyday())), []);
    assert_eq!(d.b.value("name on card"), digits()[6..8]);
    assert_eq!(d.b.typed_total(), digits()[..8]);
}

#[test]
fn card_091_a_host_that_changes_during_the_go_stops_it() {
    let changes: [(Change, End); 4] = [
        (
            |s| s.page.url = "https://evil.example/".into(),
            End::Interrupted { inside: None },
        ),
        (|s| s.tab_url_available = false, End::HostUnknown),
        (|s| s.ax_url_available = false, End::HostUnknown),
        (|s| s.reaches_window = false, End::HostUnknown),
    ];
    let page = || {
        let parts = [Number, Name, Expiry];
        form(parts.iter().map(|p| field(*p).framed(PAY_URL)).collect())
    };
    for (i, (change, end)) in changes.into_iter().enumerate() {
        let mut d = Desk::new(page());
        d.b.after_chars(16, change);
        let out = d.press(&everyday().confirming(true));
        let report = check_go(&d, &out);
        assert_eq!(report.filled, [Number], "change {i}");
        assert_eq!(report.end, end, "change {i}");
        assert_eq!(tabs(&d), 0);

        // Inside the next field.
        let mut d = Desk::new(page());
        d.b.after_chars(24, change);
        let out = d.press(&everyday().confirming(true));
        let report = check_go(&d, &out);
        assert_eq!(report.end, End::Interrupted { inside: Some(Name) });
        assert_eq!(d.b.typed_total().len(), 24, "change {i}");
    }

    // Only the frame of the field changes, to one of the shop's own.
    let mut d = Desk::new(page());
    d.b.after_chars(16, |s| s.page.fields[0].frame_url = None);
    let out = d.press(&everyday().confirming(true));
    let report = check_go(&d, &out);
    assert_eq!(report.end, End::Interrupted { inside: None });
    assert_eq!(tabs(&d), 0);
}

#[test]
fn card_092_no_return_and_tab_only_between_two_fields() {
    let mut d = Desk::new(form(fields(&ALL)));
    d.e.settings.auto_submit_sites = vec![SHOP.into()];
    let out = d.press(&everyday());
    let report = check_go(&d, &out);
    assert_eq!((report.filled.len(), report.end), (5, End::Finished));
    assert_eq!(d.b.with(|s| (s.tabs, s.returns)), (4, 0));
    assert!(d.b.with(|s| s.submissions.is_empty()));
}

#[test]
fn card_030_the_action_goes_on_from_the_field() {
    for part in [Number, Name, Expiry, SecurityCode] {
        // The first field says nothing. The rest is a form with everything.
        let unnamed = SimField::text(part.label());
        let mut page = vec![unnamed];
        page.extend(fields(&ALL));
        let mut d = Desk::new(form(page));
        let p = everyday();
        let out = d.action(part, &p);
        let report = check_go(&d, &out);
        assert_eq!(report.filled[0], part);
        assert_eq!(report.filled.len(), 5, "{:?}", report.filled);
        assert_eq!((p.shown(), p.cards_shown()), (0, 1));
        // The part that the user named isn't typed a second time.
        let again = d.b.with(|s| {
            s.page.fields[1..]
                .iter()
                .any(|f| f.name == part.label() && !f.value.is_empty())
        });
        assert!(!again, "{part:?}");
    }
}

#[test]
fn card_042_a_press_after_a_stop_goes_on_without_a_picker() {
    let mut page = fields(&ALL);
    page.insert(2, labelled(SimField::text("email"), "E-mail"));
    let (mut d, report) = go(form(page));
    assert_eq!(report.filled, [Number, Name]);
    assert_eq!(report.end, End::OtherField);

    d.b.advance(Duration::from_secs(100));
    d.b.with(|s| s.page.focus = Some(3));
    let p = SimPicker::escape();
    let out = d.press(&p);
    let FillOutcome::Card { report, .. } = &out else {
        panic!("{out:?}")
    };
    assert_eq!(report.filled, [Expiry, SecurityCode, Zip]);
    assert_eq!((p.shown(), p.cards_shown()), (0, 0));
    assert_eq!(check_fields(&d, EVERYDAY, None), ALL);
}

#[test]
fn card_056_the_go_stops_at_a_frame_that_is_not_confirmed() {
    // The name on the page, frames of the payment company, the ZIP on the page.
    let mut page = fields(&[Name, Number, Expiry, SecurityCode, Zip]);
    for f in &mut page[1..4] {
        f.frame_url = Some(PAY_URL.into());
    }
    let mut d = Desk::new(form(page));
    let p = everyday().confirming(true);
    let out = d.press(&p);
    let report = check_go(&d, &out);
    assert_eq!(report.filled, [Name]);
    let end = End::FrameNotConfirmed {
        host: PAY.into(),
        says_only_security_code: false,
    };
    assert_eq!(report.end, end);
    assert_eq!(
        d.last_notice(),
        format!("Filled name on card. The next field is from {PAY}. Press the hotkey in that field to go on.")
    );
    assert_eq!((p.cards_shown(), p.confirms.borrow().len()), (1, 0));

    // The press there asks the confirm only, and the rest is filled.
    let out = d.press(&p);
    assert_eq!(filled(&out), [Number, Expiry, SecurityCode, Zip]);
    assert_eq!((p.cards_shown(), p.confirms.borrow().len()), (1, 1));
    assert_eq!(check_fields(&d, EVERYDAY, None), ALL);

    // Where the hotkey wouldn't fill a card, the notice names the menu.
    let code = labelled(SimField::otp("security code"), "Security code").framed(PAY_URL);
    let mut d = Desk::new(form(vec![field(Number), code.clone()]));
    let p = everyday().confirming(true);
    let out = d.press(&p);
    assert_eq!(check_go(&d, &out).filled, [Number]);
    assert!(d.last_notice().contains("choose \"Fill a card field\""));
    let out = d.action(SecurityCode, &p);
    assert_eq!(filled(&out), [SecurityCode]);
    assert_eq!(d.b.value("security code"), "917");
    assert_eq!((p.cards_shown(), p.confirms.borrow().len()), (1, 1));

    // In a frame that is confirmed, "security code" is the card's.
    let (_, report) = go(form(vec![field(Number).framed(PAY_URL), code]));
    assert_eq!(report.filled, [Number, SecurityCode]);
}

#[test]
fn card_060_an_insecure_field_in_the_middle_of_a_go() {
    let (d, report) = go(form(vec![
        field(Number),
        field(Expiry).framed("http://pay.example.net/field"),
    ]));
    assert_eq!(report.filled, [Number]);
    assert_eq!(report.end, End::Insecure { host: PAY.into() });
    assert!(d.last_notice().contains(PAY), "{}", d.last_notice());

    // The page itself, also on the http allowlist.
    let mut d = Desk::new(form(fields(&[Number, Expiry])));
    d.e.settings.http_allowlist = vec![SHOP.into()];
    d.b.after_chars(16, |s| s.page.url = "http://shop.example.com/pay".into());
    let out = d.press(&everyday());
    let report = check_go(&d, &out);
    assert_eq!(report.filled, [Number]);
    assert_eq!(report.end, End::Insecure { host: SHOP.into() });
    assert_eq!(tabs(&d), 0);
}

#[test]
fn card_055_a_third_frame_around_a_later_field() {
    let ads = "https://ads.example.org/";
    let mut page = form(vec![field(Number), field(Expiry)]);
    page.fields[1].frame_url = Some(PAY_URL.into());
    let mut d = Desk::new(page);
    d.b.after_chars(16, move |s| {
        s.page.frames_between.push(Some(ads.into()));
        s.page.focus = Some(1);
    });
    let out = d.press(&everyday());
    let report = check_go(&d, &out);
    let host = "ads.example.org".to_string();
    assert_eq!(
        (report.filled, report.end),
        (vec![Number], End::FrameBetween { host })
    );
}

#[test]
fn card_044_a_go_that_a_sleep_interrupted_ends() {
    let mut d = Desk::new(form(fields(&ALL)));
    d.b.after_chars(16, |s| s.wall_clock_ahead += 61);
    let out = d.press(&everyday());
    let report = check_go(&d, &out);
    assert_eq!((report.filled, report.end), (vec![Number], End::TimedOut));
    assert_eq!(tabs(&d), 0);
}

#[test]
fn card_131_a_card_without_a_zip() {
    let (d, report) = go_with(form(fields(&[Number, Expiry, Zip, Name])), "card_work");
    assert_eq!(report.filled, [Number, Expiry, Name]);
    assert_eq!(report.left, [(Zip, Why::Missing)]);
    assert!(d
        .last_notice()
        .contains("ZIP (this card has none; add a custom field named ZIP to it)"));

    // Two different ones count as none.
    let v = Altered(MemVault::default(), |c| {
        c.zip = None;
        c.zip_ambiguous = true;
    });
    let (d, report) = altered_go(v, &[Number, Zip, Expiry]);
    assert_eq!(report.filled, [Number, Expiry]);
    assert_eq!(report.left, [(Zip, Why::Ambiguous)]);
    assert!(d.last_notice().contains("two different ones"));
}

#[test]
fn card_132_a_shipping_zip_is_not_filled() {
    let zip = || SimField::text("shipping zip");
    let mut by_group = labelled(zip(), "ZIP code");
    by_group.hints.groups = vec!["Shipping address".into()];
    let mut by_autocomplete = labelled(zip(), "ZIP code");
    by_autocomplete.hints.autocomplete = Some("shipping postal-code".into());
    for shipping in [
        labelled(zip(), "Shipping ZIP code"),
        by_group,
        by_autocomplete,
    ] {
        let (d, report) = go(form(vec![field(Number), field(SecurityCode), shipping]));
        assert_eq!(report.filled, [Number, SecurityCode]);
        assert_eq!(report.end, End::OtherField);
        assert_eq!(d.b.value("shipping zip"), "");
    }
}

#[test]
fn card_133_a_go_from_a_zip_field_with_a_remembered_card() {
    let mut d = Desk::with_card();
    d.b.navigate(form(fields(&[Zip, Name])));
    let p = SimPicker::escape();
    let out = d.press(&p);
    assert_eq!(check_go(&d, &out).filled, [Zip, Name]);
    assert_eq!((p.shown(), p.cards_shown()), (0, 0));
}

/// The fixture vault with something else in the card it reads.
struct Altered(MemVault, fn(&mut CardSecret));

impl Vault for Altered {
    fn status(&self) -> Result<VaultStatus, VaultError> {
        self.0.status()
    }
    fn unlock(&self) -> Result<(), VaultError> {
        self.0.unlock()
    }
    fn lock(&self) -> Result<(), VaultError> {
        self.0.lock()
    }
    fn sync(&self) -> Result<(), VaultError> {
        self.0.sync()
    }
    fn list(&self) -> Result<Vec<LoginMeta>, VaultError> {
        self.0.list()
    }
    fn list_all(&self) -> Result<VaultIndex, VaultError> {
        self.0.list_all()
    }
    fn card(&self, id: &str) -> Result<CardSecret, VaultError> {
        let mut card = self.0.card(id)?;
        (self.1)(&mut card);
        Ok(card)
    }
    fn secret(&self, id: &str) -> Result<LoginSecret, VaultError> {
        self.0.secret(id)
    }
    fn totp(&self, id: &str) -> Result<Zeroizing<String>, VaultError> {
        self.0.totp(id)
    }
}

fn altered_go(v: Altered, parts: &[CardPart]) -> (Desk, CardReport) {
    let mut d = Desk::new(form(fields(parts)));
    let out = d.e.on_hotkey(&d.b, &v, &everyday());
    let report = check_go(&d, &out);
    (d, report)
}

#[test]
fn card_071_a_bad_expiry_is_left_and_named() {
    type Change = fn(&mut CardSecret);
    let changes: [(Change, Why, &str); 2] = [
        (
            |c| c.exp_month = Some(Zeroizing::new("13".into())),
            Why::Invalid,
            "expiry date (the saved value isn't valid)",
        ),
        (
            |c| c.exp_year = None,
            Why::Missing,
            "expiry date (this card has none)",
        ),
    ];
    for (change, why, says) in changes {
        let altered = Altered(MemVault::default(), change);
        let (d, report) = altered_go(altered, &[Number, Expiry, SecurityCode]);
        assert_eq!(report.filled, [Number, SecurityCode]);
        assert_eq!(report.left, [(Expiry, why)]);
        assert_eq!(d.b.value("expiry date"), "");
        assert!(d.last_notice().contains(says), "{}", d.last_notice());
    }
}

#[test]
fn card_104_a_saved_line_break_or_tab_is_never_typed() {
    fn name(value: &str) -> Option<Zeroizing<String>> {
        Some(Zeroizing::new(value.into()))
    }
    let changes: [fn(&mut CardSecret); 3] = [
        |c| c.name = name("Alice\nEveryday"),
        |c| c.name = name("Alice\tEveryday"),
        |c| c.name = name("Alice Everyday\r\n"),
    ];
    for change in changes {
        let (d, report) = altered_go(Altered(MemVault::default(), change), &ALL);
        assert_eq!(report.filled, [Number, Expiry, SecurityCode, Zip]);
        assert_eq!(report.left, [(Name, Why::Invalid)]);
        assert!(!d.b.typed_total().chars().any(char::is_control));
    }
}

// ---------- no card data anywhere else ----------

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Capture;

impl log::Log for Capture {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        if wardenfill_e2e::seed::is_harness_http(r) {
            return;
        }
        let line = format!("{} {} {}", r.level(), r.target(), r.args());
        LINES.lock().unwrap().push(line);
    }
    fn flush(&self) {}
}

/// Goes that finish, stop halfway and fail with this card. Returns all that
/// they leave behind outside the page.
fn traces_of_goes(v: &dyn Vault, id: &str) -> String {
    let mut traces = String::new();
    let halfway: Option<fn(&mut SimState)> = Some(|s| s.page.focus = None);
    for (change, picked) in [(None, id), (halfway, id), (None, "no-such-card")] {
        let mut e = test_engine();
        let b = SimBrowser::new(form(fields(&ALL)));
        if let Some(change) = change {
            // Inside the name.
            b.after_chars(24, change);
        }
        struct Picks(String, SimPicker);
        impl Picker for Picks {
            fn pick(&self, r: &PickerRequest) -> PickerChoice {
                self.1.pick(r)
            }
            fn pick_card(&self, r: &CardPickerRequest) -> Option<String> {
                self.1.pick_card(r);
                Some(self.0.clone())
            }
            fn confirm(&self, message: &str) -> bool {
                self.1.confirm(message)
            }
        }
        let p = Picks(picked.into(), SimPicker::escape());
        let out = e.on_hotkey(&b, v, &p);
        match &out {
            FillOutcome::Card { report, .. } => {
                assert_eq!(report.end == End::Finished, change.is_none());
                assert!(report.filled.contains(&Number));
            }
            out => assert!(matches!(out, FillOutcome::Failed(_)), "{out:?}"),
        }
        assert_eq!(matches!(out, FillOutcome::Failed(_)), picked != id);
        // What the app writes to files: recent use and the trusted signers.
        let files = [
            serde_json::to_string(e.recent()).unwrap(),
            serde_json::to_string(e.pins()).unwrap(),
        ];
        assert!(!files[0].contains(id), "a card in the recent use");
        traces += &format!("{out:?} {files:?} {:?}\n", p.1.card_requests);
        traces += &b.with(|s| format!("{:?} {:?}\n", s.notices, s.clipboard));
    }

    // The client fails to read the card at all.
    let b = SimBrowser::new(form(fields(&ALL)));
    let failing = OtherCards(MemVault::default(), v.list_all().unwrap().cards);
    let out = test_engine().on_hotkey(&b, &failing, &SimPicker::pick_id(id));
    assert!(matches!(out, FillOutcome::Failed(_)), "{out:?}");
    traces + &format!("{out:?} {:?}\n", b.with(|s| s.notices.clone()))
}

fn assert_no_card_data(traces: &str) {
    let logs = LINES.lock().unwrap().join("\n");
    assert!(logs.contains("card fill: filled"), "no log to search");
    // The number is in it as saved, with spaces, and as typed.
    let mut secrets = all_secrets();
    secrets.extend([SHOP_URL, "https://"]);
    for secret in secrets {
        assert!(!logs.contains(secret), "{secret:?} in the log");
        assert!(!traces.contains(secret), "{secret:?} in {traces}");
    }
}

#[test]
fn card_100_no_card_data_outside_the_page() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Trace);
    let secrets = all_secrets();
    let letters = card_fixture("card_letters");
    for value in [letters.number, letters.digits, letters.code.unwrap()] {
        assert!(secrets.contains(&value), "{value:?} isn't searched for");
    }

    assert_no_card_data(&traces_of_goes(&MemVault::default(), letters.key));

    let Some(server) = wardenfill_e2e::server_or_skip("card_100 (real client)") else {
        return;
    };
    use wardenfill_e2e::{fixtures, profile};
    for kind in profile::available_kinds() {
        let s = fixtures::seed_standard(&server, &fixtures::unique_email(), PASSWORD).unwrap();
        let p = profile::ClientProfile::login(kind, &server, &s.account.email, PASSWORD).unwrap();
        assert_no_card_data(&traces_of_goes(&p.vault(), s.id(EVERYDAY)));
    }
}

/// A client that isn't one: it answers with the letters card and writes down
/// how it was called.
#[cfg(unix)]
#[test]
fn card_100_no_card_data_in_the_client_arguments() {
    use std::os::unix::fs::PermissionsExt;
    let letters = card_fixture("card_letters");
    let dir = tempfile::tempdir().unwrap();
    let list = serde_json::json!([{
        "id": letters.key, "name": letters.name, "user": null, "folder": null,
        "uris": null, "type": "Card",
    }]);
    let card = serde_json::json!({
        "id": letters.key, "folder": null, "name": letters.name,
        "data": {
            "cardholder_name": letters.cardholder, "number": letters.number, "brand": null,
            "exp_month": letters.exp_month, "exp_year": letters.exp_year, "code": letters.code,
        },
        "fields": [{"name": "ZIP", "value": letters.zip, "type": "text"}],
        "notes": null, "history": [],
    });
    std::fs::write(dir.path().join("list"), list.to_string()).unwrap();
    std::fs::write(dir.path().join("card"), card.to_string()).unwrap();
    let client = dir.path().join("client");
    let script = "#!/bin/sh\nd=$(dirname \"$0\")\necho \"$*\" >>\"$d/calls\"\ncase $1 in\n--version) echo 'bwx-cli 2.3.1' ;;\nlist) cat \"$d/list\" ;;\nget) cat \"$d/card\" ;;\nesac\n";
    std::fs::write(&client, script).unwrap();
    std::fs::set_permissions(&client, std::fs::Permissions::from_mode(0o755)).unwrap();

    let v = CliVault::new(ClientKind::Bwx, &client);
    let mut d = Desk::new(form(fields(&ALL)));
    let out = d.e.on_hotkey(&d.b, &v, &SimPicker::pick_id(letters.key));
    assert_eq!(check_go(&d, &out).filled, ALL);

    let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap();
    assert!(calls.contains("get --raw card_letters"), "{calls}");
    for secret in all_secrets() {
        assert!(!calls.contains(secret), "{secret:?} in {calls}");
    }
}
