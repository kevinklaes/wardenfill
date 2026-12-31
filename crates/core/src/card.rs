//! Payment cards from the vault. They have types of their own, so a card
//! can't end up in a list of logins, or a login in a list of cards.

use crate::platform::FieldKind;
use zeroize::Zeroizing;

/// What the card picker may show of one card entry. Nothing secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardMeta {
    pub id: String,
    pub name: String,
    /// Only if the client's list has it; the tested versions don't.
    pub brand: Option<String>,
}

/// The card entries of the vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardIndex {
    Listed(Vec<CardMeta>),
    /// The client can't tell which entries are cards.
    Unsupported {
        client: String,
    },
}

/// The data of one card as saved in the vault, wiped on drop.
#[derive(Default)]
pub struct CardSecret {
    pub number: Option<Zeroizing<String>>,
    /// The name on the card.
    pub name: Option<Zeroizing<String>>,
    pub exp_month: Option<Zeroizing<String>>,
    pub exp_year: Option<Zeroizing<String>>,
    /// The security code.
    pub code: Option<Zeroizing<String>>,
    /// The billing ZIP, from a custom field of the entry.
    pub zip: Option<Zeroizing<String>>,
    /// The entry has two different ZIPs, so `zip` is empty.
    pub zip_ambiguous: bool,
}

impl std::fmt::Debug for CardSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CardSecret(<redacted>)")
    }
}

/// One field of a payment form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CardPart {
    Number,
    Name,
    /// Month and year in one field.
    Expiry,
    ExpiryMonth,
    ExpiryYear,
    SecurityCode,
    Zip,
}

impl CardPart {
    /// What notices and the log call it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Number => "card number",
            Self::Name => "name on card",
            Self::Expiry => "expiry date",
            Self::ExpiryMonth => "expiry month",
            Self::ExpiryYear => "expiry year",
            Self::SecurityCode => "security code",
            Self::Zip => "ZIP",
        }
    }

    pub fn is_expiry(self) -> bool {
        matches!(self, Self::Expiry | Self::ExpiryMonth | Self::ExpiryYear)
    }
}

/// What the page says about a field. Never the field's content.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldHints {
    /// Title, description and the text of the label element.
    pub labels: Vec<String>,
    pub placeholder: Option<String>,
    pub dom_id: Option<String>,
    pub help: Option<String>,
    pub autocomplete: Option<String>,
    /// Names of the groups around the field. They only rule a ZIP out.
    pub groups: Vec<String>,
}

impl FieldHints {
    /// The field asks for the password that is in use now, not for a new
    /// one. `autocomplete` decides first. The help text doesn't count: "must
    /// differ from your old password" is common there.
    pub fn is_current_password(&self) -> bool {
        match self.autocomplete_name().as_deref() {
            Some("current-password") => return true,
            Some("new-password") => return false,
            _ => {}
        }
        self.labels
            .iter()
            .chain(&self.placeholder)
            .chain(&self.dom_id)
            .any(|text| split_words(text).split_whitespace().any(says_current))
    }

    /// The last word of `autocomplete`, which names the field; `webauthn`
    /// may come after it.
    fn autocomplete_name(&self) -> Option<String> {
        self.autocomplete
            .as_deref()?
            .split_whitespace()
            .map(str::to_lowercase)
            .rfind(|word| word != "webauthn")
    }
}

/// "old" and the like as a word of its own, or grown together with the
/// password as in `oldpassword` and `pwdcurrent`. Not in "threshold".
fn says_current(word: &str) -> bool {
    const PASSWORD: &[&str] = &["password", "passwd", "pass", "pwd", "pw"];
    ["current", "old", "existing"].iter().any(|says| {
        word == *says
            || word
                .strip_prefix(says)
                .is_some_and(|rest| PASSWORD.iter().any(|p| rest.starts_with(p)))
            || word
                .strip_suffix(says)
                .is_some_and(|rest| PASSWORD.contains(&rest))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recognised {
    Part(CardPart),
    /// It says only "security code": a card's, or a one-time code.
    MaybeSecurityCode,
    None,
}

/// Which card part a field asks for, from what the page says about it.
/// `dropdown` is a field to choose from; its `kind` is `Other`.
pub fn recognise(kind: FieldKind, dropdown: bool, hints: &FieldHints) -> Recognised {
    if kind == FieldKind::Other && !dropdown {
        return Recognised::None;
    }
    let secure = kind == FieldKind::Secure;
    let words = Words::new(hints);
    let found = match by_autocomplete(hints, &words) {
        Some(found) => found,
        None => by_text(secure, &words),
    };
    match found {
        Recognised::Part(part) if dropdown && !part.is_expiry() => Recognised::None,
        Recognised::MaybeSecurityCode if dropdown || secure => Recognised::None,
        Recognised::Part(part) if secure && part != CardPart::SecurityCode => Recognised::None,
        found => found,
    }
}

/// `None` if the value says nothing about the field, such as `off`.
fn by_autocomplete(hints: &FieldHints, words: &Words) -> Option<Recognised> {
    let value = hints.autocomplete.as_deref()?.to_lowercase();
    // The last word names the field; `webauthn` may come after it.
    let mut tokens = value.split_whitespace().filter(|t| *t != "webauthn");
    let name = tokens.next_back()?;
    let part = match name {
        "cc-number" => CardPart::Number,
        "cc-name" => CardPart::Name,
        "cc-exp" => CardPart::Expiry,
        "cc-exp-month" => CardPart::ExpiryMonth,
        "cc-exp-year" => CardPart::ExpiryYear,
        "cc-csc" => CardPart::SecurityCode,
        "postal-code" if !words.shipping && !tokens.any(|t| t == "shipping") => CardPart::Zip,
        "postal-code" | "one-time-code" | "username" | "current-password" | "new-password" => {
            return Some(Recognised::None)
        }
        _ if name.starts_with("cc-") => return Some(Recognised::None),
        _ => return None,
    };
    Some(Recognised::Part(part))
}

fn by_text(secure: bool, words: &Words) -> Recognised {
    if words.other_card() || words.one_time_code() {
        return Recognised::None;
    }
    let found: Vec<Recognised> = words
        .sources
        .iter()
        .map(|source| words.named_by(source, secure))
        .filter(|found| *found != Recognised::None)
        .collect();
    let code = Recognised::Part(CardPart::SecurityCode);
    match found.first() {
        None => Recognised::None,
        // "Security code" alone never decides against a clearer source.
        Some(Recognised::MaybeSecurityCode) => {
            if found.contains(&code) {
                code
            } else if found.iter().any(|f| matches!(f, Recognised::Part(_))) {
                Recognised::None
            } else {
                Recognised::MaybeSecurityCode
            }
        }
        // With the placeholder `MM`, both "Expiry (month / year)" and "Card
        // expiry" are a month.
        Some(Recognised::Part(CardPart::Expiry)) => {
            Recognised::Part(words.placeholder_half.unwrap_or_else(|| {
                match (has_month(&words.all), has_year(&words.all)) {
                    (true, false) => CardPart::ExpiryMonth,
                    (false, true) => CardPart::ExpiryYear,
                    _ => CardPart::Expiry,
                }
            }))
        }
        Some(found) => *found,
    }
}

/// Clear words for a card's security code.
const CARD_CODE: &[&str] = &[
    "cvc",
    "cvv",
    "csc",
    "cvn",
    "cvc2",
    "cvv2",
    "card security code",
    "card verification",
];

/// The words of the hints: lowercase, one space around each, ` | ` between
/// texts so that no phrase reaches from one text into the next.
struct Words {
    /// In the order in which they decide: labels, placeholder, DOM
    /// identifier, help.
    sources: [String; 4],
    /// All four together.
    all: String,
    /// The half of the expiry that the placeholder alone asks for.
    placeholder_half: Option<CardPart>,
    /// A source or a group says that this is about a delivery.
    shipping: bool,
}

impl Words {
    fn new(hints: &FieldHints) -> Self {
        let one = |text: &Option<String>| split_words(text.as_deref().unwrap_or_default());
        let many = |texts: &[String]| -> String { texts.iter().map(|t| split_words(t)).collect() };
        let sources = [
            many(&hints.labels),
            one(&hints.placeholder),
            one(&hints.dom_id),
            one(&hints.help),
        ];
        let all = sources.concat();
        let shipping = [&all, &many(&hints.groups)].into_iter().any(|text| {
            has_any(
                text,
                &["shipping", "delivery", "ship to", "deliver to", "recipient"],
            )
        });
        Self {
            sources,
            all,
            placeholder_half: hints.placeholder.as_deref().and_then(half_of_expiry),
            shipping,
        }
    }

    /// Another kind of card or document, or only the end of a number.
    fn other_card(&self) -> bool {
        // The start of a word is enough, for `giftcard` and "rewards".
        const STARTS: &[&str] = &[
            "library",
            "gift",
            "loyalty",
            "member",
            "reward",
            "voucher",
            "identity",
            "insurance",
            "passport",
            "licence",
            "license",
        ];
        const PHRASES: &[&str] = &[
            "id card",
            "idcard",
            "last 4",
            "last4",
            "last four",
            "last digits",
        ];
        STARTS.iter().any(|w| self.all.contains(&format!(" {w}"))) || has_any(&self.all, PHRASES)
    }

    /// It says "security code" and means one that was sent or generated. A
    /// clear word for the card's code still wins.
    fn one_time_code(&self) -> bool {
        const PHRASES: &[&str] = &[
            "one time",
            "onetime",
            "otp",
            "totp",
            "2fa",
            "two factor",
            "authenticator",
            "sms",
            "texted",
            "text message",
            "emailed",
            "sent",
        ];
        has_any(&self.all, &["security code"])
            && has_any(&self.all, PHRASES)
            && !has_any(&self.all, CARD_CODE)
    }

    /// The part that one source names. `secure`: only a clear security code
    /// counts as one.
    fn named_by(&self, source: &str, secure: bool) -> Recognised {
        let security_code = has_any(source, &["security code"]);
        if has_any(source, CARD_CODE) || (security_code && !secure && has_any(source, &["card"])) {
            return Recognised::Part(CardPart::SecurityCode);
        }
        if security_code {
            return Recognised::MaybeSecurityCode;
        }
        if has_any(source, &["expiry", "expiration", "expires", "exp"]) {
            match (has_month(source), has_year(source)) {
                (true, false) => return Recognised::Part(CardPart::ExpiryMonth),
                (false, true) => return Recognised::Part(CardPart::ExpiryYear),
                _ => {}
            }
            // "Expiry date" alone could be a passport's.
            if has_any(&self.all, &["card", "cc"])
                || self.sources.iter().any(|s| has_month(s) && has_year(s))
            {
                return Recognised::Part(CardPart::Expiry);
            }
        }
        if self.names_the_holder(source) {
            return Recognised::Part(CardPart::Name);
        }
        if has_any(
            source,
            &[
                "card number",
                "card no",
                "cardnumber",
                "ccnumber",
                "ccnum",
                "cc number",
            ],
        ) {
            return Recognised::Part(CardPart::Number);
        }
        if !self.shipping
            && has_any(
                source,
                &[
                    "zip",
                    "zipcode",
                    "postal code",
                    "postalcode",
                    "postcode",
                    "post code",
                ],
            )
        {
            return Recognised::Part(CardPart::Zip);
        }
        Recognised::None
    }

    fn names_the_holder(&self, source: &str) -> bool {
        // The label counts too: "First name" with the identifier `cardholder`
        // isn't the whole name.
        let without = |words: &[&str]| !has_any(source, words) && !has_any(&self.sources[0], words);
        let on_card = has_any(source, &["name on card", "name on the card", "ccname"]);
        let holder = has_any(source, &["cardholder", "card holder"])
            // The holder's other details, such as "Cardholder email".
            && without(&[
                "email", "mail", "phone", "telephone", "mobile", "address", "street", "city",
                "state", "country", "birth", "zip", "zipcode", "postal", "postcode",
            ]);
        (on_card || holder) && without(&["first", "last", "given", "family"])
    }
}

/// Splits at punctuation and at camelCase. The words without the camelCase
/// split follow, so `cardNumber` is "card number" and `ZIPcode` is "zipcode".
fn split_words(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut camel = String::from(" ");
    let mut plain = String::from(" ");
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            camel.push(' ');
            plain.push(' ');
            continue;
        }
        let prev = i.checked_sub(1).map(|p| chars[p]);
        let starts_word = c.is_uppercase()
            && prev.is_some_and(|p| {
                p.is_lowercase()
                    || p.is_numeric()
                    || (p.is_uppercase() && chars.get(i + 1).is_some_and(|n| n.is_lowercase()))
            });
        if starts_word {
            camel.push(' ');
        }
        camel.extend(c.to_lowercase());
        plain.extend(c.to_lowercase());
    }
    let mut out = String::from(" ");
    for word in camel
        .split_whitespace()
        .chain(["|"])
        .chain(plain.split_whitespace())
        .chain(["|"])
    {
        out.push_str(word);
        out.push(' ');
    }
    out
}

/// Whole words only.
fn has_any(words: &str, phrases: &[&str]) -> bool {
    phrases.iter().any(|p| words.contains(&format!(" {p} ")))
}

/// The half of the expiry that a placeholder of only month words or only year
/// words asks for. Any other word or number, as in `MM/JJ` or `12/YY`, may
/// stand for the other half, so then it doesn't decide.
fn half_of_expiry(placeholder: &str) -> Option<CardPart> {
    let text = placeholder.to_lowercase();
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let only = |of: &[&str]| !words.is_empty() && words.iter().all(|word| of.contains(word));
    if only(&["mm", "month"]) {
        Some(CardPart::ExpiryMonth)
    } else if only(&["yy", "yyyy", "year"]) {
        Some(CardPart::ExpiryYear)
    } else {
        None
    }
}

fn has_month(words: &str) -> bool {
    has_any(words, &["month", "mm", "mmyy", "mmyyyy"])
}

fn has_year(words: &str) -> bool {
    has_any(words, &["year", "yy", "yyyy", "mmyy", "mmyyyy"])
}

/// Why a part isn't filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// To choose by hand.
    Dropdown,
    /// The field has text already, or it can't be told whether it has.
    HasText,
    /// The entry doesn't have it.
    Missing,
    /// The saved value can't be typed as this part.
    Invalid,
    /// The entry has two different ones.
    Ambiguous,
    /// The filling ended before it came to such a field.
    NotReached,
}

/// The text to type for `part`, in the form the field asks for, or why there
/// is none.
pub fn value_for(
    part: CardPart,
    card: &CardSecret,
    hints: &FieldHints,
) -> Result<Zeroizing<String>, Why> {
    match part {
        CardPart::Number => number(card),
        CardPart::Name => saved(&card.name).map(copy),
        CardPart::SecurityCode => saved(&card.code).map(copy),
        CardPart::Zip if card.zip_ambiguous => Err(Why::Ambiguous),
        CardPart::Zip => saved(&card.zip).map(copy),
        CardPart::ExpiryMonth => {
            let mut out = buffer(2);
            push_two(&mut out, month(card)?);
            Ok(out)
        }
        CardPart::ExpiryYear => {
            let year = year(card)?;
            let mut out = buffer(4);
            if asks_for_long_year(hints) {
                out.push_str("20");
            }
            push_two(&mut out, year);
            Ok(out)
        }
        CardPart::Expiry => {
            let (month, year) = (month(card)?, year(card)?);
            let between = expiry_separator(hints);
            let mut out = buffer(7);
            push_two(&mut out, month);
            out.push_str(between);
            push_two(&mut out, year);
            Ok(out)
        }
    }
}

/// Room from the start: a buffer that grows leaves a copy behind.
fn buffer(capacity: usize) -> Zeroizing<String> {
    Zeroizing::new(String::with_capacity(capacity))
}

fn copy(value: &str) -> Zeroizing<String> {
    Zeroizing::new(value.to_owned())
}

fn push_two(out: &mut String, n: u8) {
    out.push(char::from(b'0' + n / 10));
    out.push(char::from(b'0' + n % 10));
}

/// The value without spaces around it. A line break or a tab, typed, could
/// submit the form or move the focus, so a value with one isn't valid.
fn saved(value: &Option<Zeroizing<String>>) -> Result<&str, Why> {
    let value = value.as_ref().ok_or(Why::Missing)?.as_str();
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(Why::Missing);
    }
    if value
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err(Why::Invalid);
    }
    Ok(trimmed)
}

fn number(card: &CardSecret) -> Result<Zeroizing<String>, Why> {
    let value = saved(&card.number)?;
    let mut out = buffer(value.len());
    for c in value.chars() {
        match c {
            '0'..='9' => out.push(c),
            '-' | '\u{2010}'..='\u{2015}' => {}
            c if c.is_whitespace() => {}
            _ => return Err(Why::Invalid),
        }
    }
    if out.is_empty() {
        return Err(Why::Invalid);
    }
    Ok(out)
}

fn digits(value: &str) -> Result<u16, Why> {
    if value.len() > 4 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Why::Invalid);
    }
    value.parse().map_err(|_| Why::Invalid)
}

fn month(card: &CardSecret) -> Result<u8, Why> {
    let value = saved(&card.exp_month)?;
    match digits(value)? {
        n @ 1..=12 if value.len() <= 2 => Ok(n as u8),
        _ => Err(Why::Invalid),
    }
}

/// The last two digits; the century is always 20.
fn year(card: &CardSecret) -> Result<u8, Why> {
    let value = saved(&card.exp_year)?;
    match (value.len(), digits(value)?) {
        (2, n) => Ok(n as u8),
        (4, n @ 2000..=2099) => Ok((n - 2000) as u8),
        _ => Err(Why::Invalid),
    }
}

/// The texts that can show a date form, the placeholder first, lowercase and
/// without spaces.
fn forms(hints: &FieldHints) -> impl Iterator<Item = String> + '_ {
    hints
        .placeholder
        .iter()
        .chain(&hints.labels)
        .chain(&hints.help)
        .chain(&hints.dom_id)
        .map(|text| {
            let text = text.chars().filter(|c| !c.is_whitespace());
            text.flat_map(char::to_lowercase).collect()
        })
}

/// What goes between the month and the last two digits of the year.
fn expiry_separator(hints: &FieldHints) -> &'static str {
    forms(hints)
        .find_map(|form| {
            if form.contains("mm/yyyy") {
                Some("/20")
            } else if form.contains("mm/yy") {
                Some("/")
            } else if form
                .match_indices("mmyy")
                .any(|(i, m)| !form[i + m.len()..].starts_with('y'))
            {
                Some("")
            } else {
                None
            }
        })
        .unwrap_or("/")
}

fn asks_for_long_year(hints: &FieldHints) -> bool {
    forms(hints)
        .find(|form| form.contains("yy"))
        .is_some_and(|form| form.contains("yyyy"))
}

/// Why the filling ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// Every part is typed.
    Finished,
    /// The focus left the page.
    EndOfForm,
    /// A login, a one-time code or any other text field came next.
    OtherField,
    /// Too many elements in a row that it doesn't fill.
    PassedOverTooMany,
    /// The next field can't be read, or the focus didn't move on.
    NextUnreadable,
    /// The next field's frame is from a host that the user hasn't confirmed.
    /// `says_only_security_code`: the hotkey wouldn't fill a card there.
    FrameNotConfirmed {
        host: String,
        says_only_security_code: bool,
    },
    /// The next field's page or frame isn't https.
    Insecure {
        host: String,
    },
    /// A frame from a third host is around the next field.
    FrameBetween {
        host: String,
    },
    /// The host of the next field's page or frame can't be read.
    HostUnknown,
    /// The focus, window, tab, app or site changed; `inside` is the part that
    /// was being typed.
    Interrupted {
        inside: Option<CardPart>,
    },
    TimedOut,
}

/// What one go through a payment form did. It has parts, reasons and hosts
/// only, so no value of a card can get into a notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardReport {
    pub filled: Vec<CardPart>,
    /// The parts it met and didn't fill.
    pub left: Vec<(CardPart, Why)>,
    pub end: End,
}

impl CardReport {
    /// The parts that aren't filled, each once: those it met, and an expiry or
    /// a security code that it never came to after the number. Some browsers'
    /// Tab jumps over dropdowns, and the notice must not sound complete then.
    pub fn not_filled(&self) -> Vec<(CardPart, Why)> {
        use CardPart::{Expiry, ExpiryMonth, ExpiryYear, Number, SecurityCode};
        let mut out: Vec<(CardPart, Why)> = Vec::new();
        for &(part, why) in &self.left {
            let done =
                self.filled.contains(&part) || (part.is_expiry() && self.filled.contains(&Expiry));
            if !done && !out.iter().any(|(p, _)| *p == part) {
                out.push((part, why));
            }
        }
        if self.filled.contains(&Number) {
            let inside = match self.end {
                End::Interrupted { inside } => inside,
                _ => None,
            };
            let met = |part: CardPart| {
                self.filled.contains(&part)
                    || self.left.iter().any(|(p, _)| *p == part)
                    || inside == Some(part)
            };
            let unreached = match (met(Expiry), met(ExpiryMonth), met(ExpiryYear)) {
                (false, false, false) => Some(Expiry),
                (false, true, false) => Some(ExpiryYear),
                (false, false, true) => Some(ExpiryMonth),
                _ => None,
            };
            out.extend(unreached.map(|part| (part, Why::NotReached)));
            if !met(SecurityCode) {
                out.push((SecurityCode, Why::NotReached));
            }
        }
        out
    }

    /// The one notice about it.
    pub fn message(&self) -> String {
        let filled = one_expiry(self.filled.iter().map(|part| (*part, ())).collect());
        let (unreached, by_hand): (Vec<_>, Vec<_>) = one_expiry(self.not_filled())
            .into_iter()
            .partition(|(_, why)| *why == Why::NotReached);

        let mut out = match filled.is_empty() {
            true => "Nothing was filled.".to_owned(),
            false => format!("Filled {}.", list(&filled)),
        };
        if !by_hand.is_empty() {
            let parts: Vec<String> = by_hand
                .iter()
                .map(|(part, why)| format!("{} ({})", part.label(), reason(*part, *why)))
                .collect();
            out.push_str(&format!(" By hand: {}.", parts.join(", ")));
        }
        if !unreached.is_empty() {
            out.push_str(&format!(" Not reached: {}.", list(&unreached)));
        }
        if let Some(end) = self.end.message() {
            out.push(' ');
            out.push_str(&end);
        }
        out
    }
}

impl End {
    fn message(&self) -> Option<String> {
        Some(match self {
            Self::Finished | Self::EndOfForm | Self::OtherField => return None,
            Self::PassedOverTooMany | Self::NextUnreadable => {
                "Press the hotkey in the next card field to go on.".into()
            }
            Self::FrameNotConfirmed {
                host,
                says_only_security_code: false,
            } => format!("The next field is from {host}. Press the hotkey in that field to go on."),
            Self::FrameNotConfirmed {
                host,
                says_only_security_code: true,
            } => format!(
                "The next field is from {host}. Click into it and choose \"Fill a card field\" in wardenfill's menu to go on."
            ),
            Self::Insecure { host } => {
                format!("Stopped: the next field is on {host}, which isn't secure (https).")
            }
            Self::FrameBetween { host } => {
                format!("Stopped: the next field is inside a frame from {host}.")
            }
            Self::HostUnknown => "Stopped: can't tell which site the next field is from.".into(),
            Self::Interrupted { inside: Some(part) } => format!(
                "Stopped in the middle of the {}: focus changed. Check that field.",
                part.label()
            ),
            Self::Interrupted { inside: None } => "Stopped: focus changed.".into(),
            Self::TimedOut => {
                "Stopped: it took too long. Press the hotkey in the next card field to go on.".into()
            }
        })
    }
}

fn reason(part: CardPart, why: Why) -> &'static str {
    match why {
        Why::Dropdown => "a dropdown",
        Why::HasText => "not empty, or can't be checked",
        Why::Missing if part == CardPart::Zip => {
            "this card has none; add a custom field named ZIP to it"
        }
        Why::Missing => "this card has none",
        Why::Invalid => "the saved value isn't valid",
        Why::Ambiguous => "this card has two different ones",
        Why::NotReached => "not reached",
    }
}

/// Month and year with the same result are named as one expiry date.
fn one_expiry<T: Copy + PartialEq>(mut parts: Vec<(CardPart, T)>) -> Vec<(CardPart, T)> {
    let at = |part| parts.iter().position(|(p, _)| *p == part);
    if let (Some(month), Some(year)) = (at(CardPart::ExpiryMonth), at(CardPart::ExpiryYear)) {
        if parts[month].1 == parts[year].1 {
            parts[month.min(year)].0 = CardPart::Expiry;
            parts.remove(month.max(year));
        }
    }
    parts
}

fn list<T>(parts: &[(CardPart, T)]) -> String {
    let names: Vec<&str> = parts.iter().map(|(part, _)| part.label()).collect();
    match names.split_last() {
        Some((last, [])) => (*last).to_owned(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use CardPart::*;
    use Recognised::{MaybeSecurityCode, Part};

    const NOT: Recognised = Recognised::None;

    fn label(text: &str) -> FieldHints {
        FieldHints {
            labels: vec![text.into()],
            ..Default::default()
        }
    }

    fn placeholder(text: &str) -> FieldHints {
        label("").placeholder(text)
    }

    fn dom_id(text: &str) -> FieldHints {
        label("").dom_id(text)
    }

    fn autocomplete(text: &str) -> FieldHints {
        label("").autocomplete(text)
    }

    #[test]
    fn a_field_for_the_current_password() {
        for hints in [
            label("Current password"),
            label("Your existing password"),
            label("CURRENT PASSWORD *"),
            placeholder("Old password"),
            dom_id("oldPassword"),
            dom_id("old_password"),
            dom_id("oldpwd"),
            dom_id("currentpassword"),
            dom_id("password-current"),
            dom_id("passwordold"),
            autocomplete("current-password"),
            autocomplete("section-login Current-Password webauthn"),
            // One word for it is enough, also beside "new".
            label("New password").dom_id("current-password-new"),
            label("Not your old password"),
            label("New password").autocomplete("current-password"),
            label("Old password").autocomplete("off"),
        ] {
            assert!(hints.is_current_password(), "{hints:?}");
        }
        let mut help = label("New password");
        help.help = Some("Must differ from your old password".into());
        for hints in [
            help,
            FieldHints::default(),
            label("Password"),
            label("New password"),
            label("Repeat password"),
            label("Household password"),
            label("Recurrent threshold"),
            placeholder("Golden password"),
            dom_id("passwordThreshold"),
            autocomplete("new-password"),
            label("Old password").autocomplete("new-password"),
        ] {
            assert!(!hints.is_current_password(), "{hints:?}");
        }
    }

    impl FieldHints {
        fn placeholder(mut self, text: &str) -> Self {
            self.placeholder = Some(text.into());
            self
        }
        fn dom_id(mut self, text: &str) -> Self {
            self.dom_id = Some(text.into());
            self
        }
        fn help(mut self, text: &str) -> Self {
            self.help = Some(text.into());
            self
        }
        fn autocomplete(mut self, text: &str) -> Self {
            self.autocomplete = Some(text.into());
            self
        }
        fn group(mut self, text: &str) -> Self {
            self.groups.push(text.into());
            self
        }
    }

    fn check(kind: FieldKind, dropdown: bool, cases: Vec<(FieldHints, Recognised)>) {
        for (hints, expected) in cases {
            assert_eq!(recognise(kind, dropdown, &hints), expected, "{hints:?}");
        }
    }

    fn check_text(cases: Vec<(FieldHints, Recognised)>) {
        check(FieldKind::Text, false, cases);
    }

    #[test]
    fn card_010_each_part_from_each_source() {
        for (part, texts) in [
            (
                Number,
                ["Card number", "card-number", "cardNumber", "Card no."],
            ),
            (
                Name,
                [
                    "Name on card",
                    "Name on the card",
                    "cardholderName",
                    "Card holder",
                ],
            ),
            (
                Expiry,
                ["Card expiry", "Expires (MM / YY)", "cc-exp", "expMMYY"],
            ),
            (
                ExpiryMonth,
                ["Expiry month", "exp-mm", "cardExpMonth", "Expiration (MM)"],
            ),
            (
                ExpiryYear,
                ["Expiration year", "exp_yyyy", "cardExpYear", "Expires YY"],
            ),
            (
                SecurityCode,
                [
                    "CVC",
                    "cvv2",
                    "cardSecurityCode",
                    "Security code of your card",
                ],
            ),
            (Zip, ["ZIP code", "postalCode", "Postcode", "ZIPcode"]),
        ] {
            for text in texts {
                check_text(vec![
                    (label(text), Part(part)),
                    (placeholder(text), Part(part)),
                    (dom_id(text), Part(part)),
                    (label("").help(text), Part(part)),
                ]);
            }
        }
    }

    #[test]
    fn card_010_autocomplete_decides() {
        check_text(vec![
            (autocomplete("cc-number"), Part(Number)),
            (autocomplete("section-a billing CC-NUMBER"), Part(Number)),
            (autocomplete("cc-name"), Part(Name)),
            (autocomplete("cc-exp"), Part(Expiry)),
            (autocomplete("cc-exp-month"), Part(ExpiryMonth)),
            (autocomplete("cc-exp-year"), Part(ExpiryYear)),
            (autocomplete("cc-csc"), Part(SecurityCode)),
            (autocomplete("billing postal-code"), Part(Zip)),
            (
                label("Security code").autocomplete("cc-csc"),
                Part(SecurityCode),
            ),
            (label("Card number").autocomplete("cc-type"), NOT),
            (label("Name on card").autocomplete("cc-given-name"), NOT),
            (
                label("Card security code").autocomplete("one-time-code"),
                NOT,
            ),
            (label("Card number").autocomplete("username webauthn"), NOT),
            (label("Card number").autocomplete("off"), Part(Number)),
            (label("Card number").autocomplete("list"), Part(Number)),
            (label("Card number").autocomplete(""), Part(Number)),
        ]);
    }

    #[test]
    fn card_010_sources_together() {
        check_text(vec![
            // The first source that names a part decides.
            (label("Card number").dom_id("cvc"), Part(Number)),
            (
                label("Payment").placeholder("CVC").dom_id("cardNumber"),
                Part(SecurityCode),
            ),
            // "Security code" alone doesn't decide against a clearer one.
            (label("Security code"), MaybeSecurityCode),
            (label("Security code").dom_id("cvc"), Part(SecurityCode)),
            (label("Security code").dom_id("cardNumber"), NOT),
            (label("Security code").dom_id("field-3"), MaybeSecurityCode),
            // A date hint in another source.
            (label("Expiry date").placeholder("MM / YY"), Part(Expiry)),
            (label("Card expiry").placeholder("MM"), Part(ExpiryMonth)),
            (label("Card expiry").placeholder("YYYY"), Part(ExpiryYear)),
            (label("Card expiry").placeholder("MMyy"), Part(Expiry)),
            (
                label("Expiry date").dom_id("card-expiry-year"),
                Part(ExpiryYear),
            ),
        ]);
        // Two labels don't make one phrase.
        let mut split = label("Card");
        split.labels.push("Number".into());
        check_text(vec![(split, NOT)]);
    }

    #[test]
    fn card_010_the_placeholder_decides_which_half() {
        const BOTH: &str = "Expiry (month / year)";
        let row = |text: &str, inside: &str| label(text).placeholder(inside);
        let by_id = |inside| row("Card expiry", inside).dom_id("card-exp-month-year");
        let by_help = |inside| row("Expiry date", inside).help("Month and year of expiry");
        let cases = vec![
            // Only a month, or only a year.
            (row(BOTH, "MM"), Part(ExpiryMonth), "03"),
            (row("Expiry date (MM/YY)", "MM"), Part(ExpiryMonth), "03"),
            (row(BOTH, "YY"), Part(ExpiryYear), "29"),
            (row(BOTH, "YYYY"), Part(ExpiryYear), "2029"),
            (row("Expiry (MM/YYYY)", "YY"), Part(ExpiryYear), "29"),
            (row("Expiry date (MM/YY)", "YYYY"), Part(ExpiryYear), "2029"),
            (row(BOTH, "Month"), Part(ExpiryMonth), "03"),
            (row(BOTH, "Year"), Part(ExpiryYear), "29"),
            // Another text than the label names both, or the other half.
            (by_id("MM"), Part(ExpiryMonth), "03"),
            (by_id("YY"), Part(ExpiryYear), "29"),
            (by_help("MM"), Part(ExpiryMonth), "03"),
            (by_help("YY"), Part(ExpiryYear), "29"),
            (
                row("Card expiry", "MM").dom_id("expYear"),
                Part(ExpiryMonth),
                "03",
            ),
            // Case, spaces and punctuation don't matter.
            (row(BOTH, "mm"), Part(ExpiryMonth), "03"),
            (row(BOTH, " MM * "), Part(ExpiryMonth), "03"),
            (row(BOTH, "YYyy"), Part(ExpiryYear), "2029"),
            // Both, none, or something else beside it: the whole expiry.
            (row(BOTH, "MM/YY"), Part(Expiry), "03/29"),
            (row(BOTH, "MM / YYYY"), Part(Expiry), "03/2029"),
            (row(BOTH, "MMYY"), Part(Expiry), "0329"),
            (row(BOTH, "MM/JJ"), Part(Expiry), "03/29"),
            (row(BOTH, "12/YY"), Part(Expiry), "03/29"),
            (row(BOTH, ""), Part(Expiry), "03/29"),
            (label(BOTH), Part(Expiry), "03/29"),
            // `autocomplete` decides first, if it names a field.
            (
                row(BOTH, "MM").autocomplete("cc-exp"),
                Part(Expiry),
                "03/29",
            ),
            (
                row(BOTH, "YY").autocomplete("cc-exp-month"),
                Part(ExpiryMonth),
                "03",
            ),
            (row(BOTH, "MM").autocomplete("off"), Part(ExpiryMonth), "03"),
            // A label that names one half, or neither, is as before.
            (row("Card expiry", "MM"), Part(ExpiryMonth), "03"),
            (row("Expiry month", "YY"), Part(ExpiryMonth), "03"),
            (row("Expiry year", "MM"), Part(ExpiryYear), "29"),
            // It makes no field a card field.
            (row("Expiry date", "MM"), NOT, ""),
            (row("Passport expiry (month / year)", "MM"), NOT, ""),
        ];
        let card = expiring("3", "2029");
        let mut wrong = Vec::new();
        for (hints, expected, text) in cases {
            let found = recognise(FieldKind::Text, false, &hints);
            let value = match found {
                Part(part) => typed(part, &card, &hints).unwrap(),
                _ => String::new(),
            };
            if (found, value.as_str()) != (expected, text) {
                wrong.push(format!(
                    "{found:?} {value:?}, not {expected:?} {text:?}: {hints:?}"
                ));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn card_010_the_placeholder_in_a_password_field_or_dropdown() {
        let hints = || label("Expiry (month / year)").placeholder("MM");
        check(FieldKind::Secure, false, vec![(hints(), NOT)]);
        check(FieldKind::Other, true, vec![(hints(), Part(ExpiryMonth))]);
    }

    #[test]
    fn card_010_dropdown_is_only_an_expiry_part() {
        check(
            FieldKind::Other,
            true,
            vec![
                (label("Expiry month"), Part(ExpiryMonth)),
                (autocomplete("cc-exp-year"), Part(ExpiryYear)),
                (label("Card expiry"), Part(Expiry)),
                (label("Card number"), NOT),
                (label("Security code"), NOT),
                (autocomplete("postal-code"), NOT),
            ],
        );
        // A button isn't a field at all.
        check(FieldKind::Other, false, vec![(label("Card number"), NOT)]);
    }

    #[test]
    fn card_011_words_that_are_not_enough() {
        for text in [
            "",
            "Name",
            "Number",
            "Code",
            "Card",
            "Expiry date",
            "Month",
            "MM/YY",
            "Phone number",
            "Discard number",
            "Library card number",
            "Gift card number",
            "Giftcard: card number",
            "Loyalty card number",
            "Membership card no",
            "Rewards card number",
            "ID card number",
            "Identity card number",
            "Insurance card number",
            "Passport expiry month",
            "Driving licence card number",
            "Last 4 digits of your card number",
            "cardNumberLast4",
            "Cardholder first name",
            "Cardholder email",
            "One-time code",
        ] {
            check_text(vec![(label(text), NOT), (label("").help(text), NOT)]);
        }
        check_text(vec![
            (label("Library card").dom_id("cardNumber"), NOT),
            (label("First name").dom_id("cardholder"), NOT),
            (label("Cardholder ZIP"), Part(Zip)),
        ]);
        // A one-time code, whichever text says so.
        for text in [
            "One-time security code",
            "Enter the security code we texted you to confirm your card",
            "Security code from your authenticator app",
            "2FA security code",
            "Enter the security code sent to your phone",
            "Security code we've sent you",
            "Enter the security code sent to you to confirm your card",
        ] {
            check_text(vec![
                (label(text), NOT),
                (label("").help(text), NOT),
                (label(text).dom_id("cvc"), Part(SecurityCode)),
                (label(text).autocomplete("cc-csc"), Part(SecurityCode)),
            ]);
        }
        check_text(vec![
            (label("Security code").dom_id("otp"), NOT),
            (label("Security code").dom_id("smsCode"), NOT),
            (
                label("Security code").help("Code from the text message"),
                NOT,
            ),
            (label("Security code of your card").dom_id("otp"), NOT),
            (label("Security code"), MaybeSecurityCode),
            (label("Security code of your card"), Part(SecurityCode)),
        ]);
    }

    #[test]
    fn card_012_password_field_only_with_a_clear_security_code() {
        check(
            FieldKind::Secure,
            false,
            vec![
                (label("CVV"), Part(SecurityCode)),
                (label("Card security code"), Part(SecurityCode)),
                (label("Card verification number"), Part(SecurityCode)),
                (autocomplete("cc-csc"), Part(SecurityCode)),
                (label("Security code").dom_id("cvc"), Part(SecurityCode)),
                (label("Security code"), NOT),
                (label("Security code of your card"), NOT),
                (label("Password"), NOT),
                (label("Card number"), NOT),
                (autocomplete("cc-number"), NOT),
                (label("CVV").autocomplete("current-password"), NOT),
            ],
        );
    }

    #[test]
    fn card_132_shipping_zip_is_not_a_card_part() {
        check_text(vec![
            (label("Shipping ZIP code"), NOT),
            (label("ZIP").dom_id("shippingZip"), NOT),
            (label("ZIP").dom_id("shipToZip"), NOT),
            (label("ZIP").group("Delivery address"), NOT),
            (label("ZIP").group("Payment").group("Recipient"), NOT),
            (autocomplete("shipping postal-code"), NOT),
            (label("ZIP").autocomplete("shipping postal-code"), NOT),
            (autocomplete("postal-code").group("Shipping address"), NOT),
            (label("ZIP").group("Billing address"), Part(Zip)),
            // A group says nothing about the other parts.
            (label("Card number").group("Shipping address"), Part(Number)),
        ]);
    }

    fn some(value: &str) -> Option<Zeroizing<String>> {
        Some(Zeroizing::new(value.into()))
    }

    fn typed(part: CardPart, card: &CardSecret, hints: &FieldHints) -> Result<String, Why> {
        value_for(part, card, hints).map(|value| value.to_string())
    }

    fn expiring(month: &str, year: &str) -> CardSecret {
        CardSecret {
            exp_month: some(month),
            exp_year: some(year),
            ..Default::default()
        }
    }

    #[test]
    fn card_070_expiry_in_every_form() {
        for (hints, expected) in [
            (placeholder("MM / YY"), "03/29"),
            (placeholder("MM/YYYY"), "03/2029"),
            (placeholder("mm / yyyy"), "03/2029"),
            (placeholder("MMYY"), "0329"),
            (label("Expiry (MMYY)"), "0329"),
            (label("Card expiry"), "03/29"),
            (placeholder("MMYYYY"), "03/29"),
            (placeholder("MM-YYYY"), "03/29"),
            (label("Expiry MM/YYYY").placeholder("MM/YY"), "03/29"),
            (label("Expiry MM/YYYY").placeholder("Expiry"), "03/2029"),
        ] {
            for card in [
                expiring("3", "2029"),
                expiring("03", "29"),
                expiring(" 3 ", " 2029 "),
            ] {
                assert_eq!(typed(Expiry, &card, &hints).unwrap(), expected, "{hints:?}");
            }
        }
        for (hints, year) in [
            (label("Expiry year"), "31"),
            (placeholder("YY"), "31"),
            (placeholder("YYYY"), "2031"),
            (label("Year (YYYY)").placeholder("YY"), "31"),
        ] {
            for card in [expiring("12", "31"), expiring("12", "2031")] {
                assert_eq!(typed(ExpiryYear, &card, &hints).unwrap(), year, "{hints:?}");
                assert_eq!(typed(ExpiryMonth, &card, &hints).unwrap(), "12");
            }
        }
        let none = FieldHints::default();
        assert_eq!(typed(ExpiryMonth, &expiring("3", ""), &none).unwrap(), "03");
        assert_eq!(
            typed(ExpiryYear, &expiring("", "2000"), &none).unwrap(),
            "00"
        );
    }

    #[test]
    fn card_071_month_or_year_missing_or_not_valid() {
        let none = FieldHints::default();
        for month in ["0", "00", "13", "003", "1a", "+3", "-1", "March", "٣"] {
            let card = expiring(month, "2029");
            assert_eq!(
                typed(ExpiryMonth, &card, &none),
                Err(Why::Invalid),
                "{month}"
            );
            assert_eq!(typed(Expiry, &card, &none), Err(Why::Invalid), "{month}");
        }
        for year in ["9", "029", "1999", "2100", "20291", "+029", "2 29", "next"] {
            let card = expiring("3", year);
            assert_eq!(typed(ExpiryYear, &card, &none), Err(Why::Invalid), "{year}");
            assert_eq!(typed(Expiry, &card, &none), Err(Why::Invalid), "{year}");
        }
        for card in [
            expiring("", "2029"),
            expiring("3", " "),
            CardSecret::default(),
        ] {
            assert_eq!(typed(Expiry, &card, &none), Err(Why::Missing));
        }
    }

    #[test]
    fn card_088_number_as_digits_only() {
        for (saved, expected) in [
            ("9999 1234 5678 9012", Ok("9999123456789012")),
            ("9999-1234-5678-9012", Ok("9999123456789012")),
            (" 9999\u{a0}1234 ", Ok("99991234")),
            ("9999 1234 5678 901x", Err(Why::Invalid)),
            ("9999/1234", Err(Why::Invalid)),
            ("-", Err(Why::Invalid)),
            ("  ", Err(Why::Missing)),
        ] {
            let card = CardSecret {
                number: some(saved),
                ..Default::default()
            };
            let got = typed(Number, &card, &FieldHints::default());
            assert_eq!(got, expected.map(String::from), "{saved}");
        }
    }

    #[test]
    fn card_104_line_breaks_and_tabs_are_never_typed() {
        let none = FieldHints::default();
        for bad in ["9\n9", "99\t", "99\r\n", "\u{1b}99", "9\u{2028}9"] {
            let card = CardSecret {
                number: some(bad),
                name: some(bad),
                exp_month: some(bad),
                exp_year: some(bad),
                code: some(bad),
                zip: some(bad),
                zip_ambiguous: false,
            };
            for part in [
                Number,
                Name,
                Expiry,
                ExpiryMonth,
                ExpiryYear,
                SecurityCode,
                Zip,
            ] {
                assert_eq!(
                    typed(part, &card, &none),
                    Err(Why::Invalid),
                    "{part:?} {bad:?}"
                );
            }
        }
    }

    #[test]
    fn name_code_and_zip_are_typed_as_saved() {
        let none = FieldHints::default();
        let mut card = CardSecret {
            name: some(" Alice  Everyday "),
            code: some("017"),
            zip: some("K1A 0B1"),
            ..Default::default()
        };
        assert_eq!(typed(Name, &card, &none).unwrap(), "Alice  Everyday");
        assert_eq!(typed(SecurityCode, &card, &none).unwrap(), "017");
        assert_eq!(typed(Zip, &card, &none).unwrap(), "K1A 0B1");
        card.zip = None;
        assert_eq!(typed(Zip, &card, &none), Err(Why::Missing));
        card.zip_ambiguous = true;
        assert_eq!(typed(Zip, &card, &none), Err(Why::Ambiguous));
    }

    fn report(filled: &[CardPart], left: &[(CardPart, Why)], end: End) -> CardReport {
        CardReport {
            filled: filled.to_vec(),
            left: left.to_vec(),
            end,
        }
    }

    #[test]
    fn notice_names_what_was_filled_and_what_is_left() {
        let dropdowns = [
            (ExpiryMonth, Why::Dropdown),
            (ExpiryYear, Why::Dropdown),
            (Zip, Why::Missing),
        ];
        for (report, expected) in [
            (
                report(&[Number, SecurityCode], &dropdowns, End::EndOfForm),
                "Filled card number and security code. By hand: expiry date (a dropdown), ZIP (this card has none; add a custom field named ZIP to it).",
            ),
            (
                report(&[Number, ExpiryMonth, ExpiryYear, SecurityCode, Zip], &[], End::Finished),
                "Filled card number, expiry date, security code and ZIP.",
            ),
            (
                report(&[], &[(ExpiryMonth, Why::Dropdown)], End::Finished),
                "Nothing was filled. By hand: expiry month (a dropdown).",
            ),
            (
                // Met with text first, then filled in another field.
                report(&[Name], &[(Name, Why::HasText), (Zip, Why::Ambiguous)], End::OtherField),
                "Filled name on card. By hand: ZIP (this card has two different ones).",
            ),
            (
                report(
                    &[Name],
                    &[],
                    End::FrameNotConfirmed {
                        host: "pay.example.net".into(),
                        says_only_security_code: false,
                    },
                ),
                "Filled name on card. The next field is from pay.example.net. Press the hotkey in that field to go on.",
            ),
            (
                report(&[Name], &[], End::Insecure { host: "pay.example.net".into() }),
                "Filled name on card. Stopped: the next field is on pay.example.net, which isn't secure (https).",
            ),
        ] {
            assert_eq!(report.message(), expected);
        }
    }

    #[test]
    fn card_089_notice_names_an_expiry_or_code_never_reached() {
        /// Filled, left with a reason, and expected as never reached.
        type Case<'a> = (&'a [CardPart], &'a [(CardPart, Why)], &'a [CardPart]);
        let cases: [Case; 8] = [
            (&[Number], &[], &[Expiry, SecurityCode]),
            (&[Number, SecurityCode], &[], &[Expiry]),
            (&[Number, Expiry], &[], &[SecurityCode]),
            (&[Number, ExpiryMonth, SecurityCode], &[], &[ExpiryYear]),
            (&[Number, ExpiryYear, SecurityCode], &[], &[ExpiryMonth]),
            // Met but not filled is named with its own reason.
            (&[Number, Expiry], &[(SecurityCode, Why::Missing)], &[]),
            (&[Number, Expiry, SecurityCode], &[], &[]),
            // Without the number this was a press in the middle of a form.
            (&[SecurityCode], &[], &[]),
        ];
        for (filled, left, expected) in cases {
            let not_filled = report(filled, left, End::EndOfForm).not_filled();
            let unreached: Vec<CardPart> = not_filled
                .into_iter()
                .filter(|(_, why)| *why == Why::NotReached)
                .map(|(part, _)| part)
                .collect();
            assert_eq!(unreached, expected, "{filled:?} {left:?}");
        }
        assert_eq!(
            report(&[Number, SecurityCode], &[], End::EndOfForm).message(),
            "Filled card number and security code. Not reached: expiry date."
        );
        // The part it stopped in was reached.
        let inside = End::Interrupted {
            inside: Some(Expiry),
        };
        assert_eq!(
            report(&[Number], &[], inside).message(),
            "Filled card number. Not reached: security code. Stopped in the middle of the expiry date: focus changed. Check that field."
        );
    }

    #[test]
    fn debug_output_shows_no_card_data() {
        let c = CardSecret {
            number: Some(Zeroizing::new("9999 1111".into())),
            zip_ambiguous: true,
            ..Default::default()
        };
        assert_eq!(format!("{c:?}"), "CardSecret(<redacted>)");
    }
}
