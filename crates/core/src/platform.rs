//! What the fill engine needs from the operating system and the UI.
//!
//! The macOS crate implements these with Accessibility, AppleScript,
//! CoreGraphics key events and AppKit. The acceptance tests implement them
//! with a simulated browser so the engine's decisions can be checked end to
//! end on any OS.

use std::time::{Duration, Instant};

use crate::card::{CardMeta, FieldHints};

/// The frontmost application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppId {
    pub bundle_id: String,
    pub pid: i32,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// An editable plain text field (`AXTextField`, `AXTextArea`, combo box).
    Text,
    /// A password field (`AXSecureTextField` subrole).
    Secure,
    /// Anything else: a button, a link, static text, the page itself.
    Other,
}

/// The element that has keyboard focus, as read through Accessibility.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusedElement {
    /// Identity of the element for the duration of a fill. Two reads of the
    /// same element must give the same token; different elements must not.
    pub token: u64,
    /// Identity of the element's window.
    pub window_token: u64,
    pub kind: FieldKind,
    /// The element is inside the page content (an `AXWebArea`), not the
    /// address bar or other browser chrome.
    pub in_web_content: bool,
    /// `AXURL` of the nearest enclosing web area: the document (or frame)
    /// that holds the field.
    pub document_url: Option<String>,
    /// `AXURL` of the outermost web area in the window: the top-level page.
    pub top_document_url: Option<String>,
    /// Title, placeholder or label suggests a one-time-code field.
    pub looks_like_otp: bool,
    /// `AXURL` of every web area from the field up to the window, innermost
    /// first. `None` where a web area doesn't show its address.
    pub web_area_urls: Vec<Option<String>>,
    /// The way up was read whole, to the window. If not, there can be web
    /// areas that nobody saw, and `top_document_url` can be a frame.
    pub reached_window: bool,
    /// Identity of the outermost web area. It tells two tabs apart that show
    /// the same site.
    pub page_token: Option<u64>,
    /// A field to choose a value from (`AXPopUpButton`). Its `kind` is
    /// `Other`.
    pub dropdown: bool,
}

/// Whether a field has text in it. Never the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldContent {
    Empty,
    HasText,
    /// The browser doesn't say.
    Unknown,
}

/// The focused element with what the page says about it, from one read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusedField {
    pub focus: FocusedElement,
    pub hints: FieldHints,
    pub content: FieldContent,
}

/// Result of asking the browser for its current tab's URL with AppleScript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptUrl {
    Url(String),
    /// The user denied (or hasn't granted) Automation for this browser.
    PermissionDenied,
    /// No window or tab, or the script failed for another reason.
    Unavailable(String),
}

/// Who signed an app's code, as read from its signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signer {
    /// A developer team (Developer ID or App Store), by team identifier.
    Team(String),
    /// Apple's own software.
    Apple,
    /// Signed without an identity (ad hoc), as local builds are.
    AdHoc,
    /// No valid signature.
    Unsigned,
    /// The signature couldn't be checked.
    Unknown(String),
}

impl Signer {
    /// The value stored when an app is first trusted.
    pub fn pin(&self) -> Option<String> {
        match self {
            Self::Team(t) => Some(format!("team:{t}")),
            Self::Apple => Some("apple".into()),
            _ => None,
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Self::Team(t) => format!("developer team {t}"),
            Self::Apple => "Apple".into(),
            Self::AdHoc => "no identity (ad hoc)".into(),
            Self::Unsigned => "nobody (not signed)".into(),
            Self::Unknown(e) => format!("unknown ({e})"),
        }
    }
}

pub fn describe_pin(pin: &str) -> String {
    match pin.strip_prefix("team:") {
        Some(t) => format!("developer team {t}"),
        None if pin == "apple" => "Apple".into(),
        None => pin.to_string(),
    }
}

/// Where this macOS version keeps the permission to read and control other
/// apps. macOS 27.3 took it out of the Accessibility page.
pub fn permission_setting(major: isize, minor: isize) -> &'static str {
    if (major, minor) >= (27, 3) {
        "System Settings > Privacy & Security > System & App Protection Override (choose Override System Protections)"
    } else {
        "System Settings > Privacy & Security > Accessibility"
    }
}

pub trait Platform {
    fn accessibility_trusted(&self) -> bool;
    /// Where the user turns that permission on.
    fn permission_setting(&self) -> &'static str;
    /// macOS refuses to let us read the focused element or what is around it,
    /// although `accessibility_trusted` says yes. Since macOS 27.3 a
    /// permission for chosen apps can cover a browser but not its pages.
    fn focus_read_refused(&self) -> bool;
    fn frontmost_app(&self) -> Option<AppId>;
    fn focused_element(&self) -> Option<FocusedElement>;
    /// The focused element with its hints and whether it is empty. Costs more
    /// reads than `focused_element`, which the guards call while typing.
    fn focused_field(&self) -> Option<FocusedField>;
    /// The same for saving a login, where the field can be a password field
    /// of the page. An implementation never asks for what is in the field:
    /// only the number of characters counts, and without it the content is
    /// `Unknown`.
    fn password_field(&self) -> Option<FocusedField>;
    fn script_tab_url(&self, browser: &crate::context::Browser) -> ScriptUrl;
    /// Who signed the app's code.
    fn app_signer(&self, app: &AppId) -> Signer;

    /// Types the text as Unicode key events into whatever has focus.
    fn type_text(&self, text: &str);
    fn press_tab(&self);
    fn press_return(&self);

    /// Puts text on the clipboard marked as concealed, and clears it after
    /// `clear_after` unless the clipboard changed in the meantime.
    fn set_clipboard_concealed(&self, text: &str, clear_after: Duration);

    /// After the picker or a confirm dialog closed, gives keyboard focus back
    /// to the app the fill is for (waits for it to come back to the front).
    fn return_to(&self, _app: &AppId) {}

    /// Shows a short notice to the user.
    fn notify(&self, message: &str);

    fn now(&self) -> Instant;
    fn sleep(&self, d: Duration);
    /// Seconds since the Unix epoch (for TOTP period edges).
    fn unix_time(&self) -> u64;
}

/// One row in the picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerItem {
    pub id: String,
    pub name: String,
    pub username: Option<String>,
    /// The login is saved for this page. Unmatched rows come from search.
    pub matched: bool,
    pub has_totp: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PickerRequest {
    /// Host shown to the user (punycode for IDNs).
    pub host: String,
    pub items: Vec<PickerItem>,
    pub preselect: Option<usize>,
    /// Markers such as "Not encrypted" or "Site not confirmed".
    pub notes: Vec<String>,
    /// Every other login in the vault (names and usernames only), for
    /// typing to search beyond `items`. Picking one needs the same confirm
    /// as any login not saved for the page.
    pub others: Vec<PickerItem>,
}

impl PickerRequest {
    /// The row with this id, listed or found by search.
    pub fn find(&self, id: &str) -> Option<&PickerItem> {
        self.items
            .iter()
            .chain(self.others.iter())
            .find(|i| i.id == id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerAction {
    Fill,
    FillCode,
    CopyUsername,
    CopyPassword,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerChoice {
    Item { id: String, action: PickerAction },
    Cancelled,
}

impl PickerChoice {
    /// The ID of the row to fill, if that is what the user chose.
    pub fn filled(self) -> Option<String> {
        match self {
            Self::Item {
                id,
                action: PickerAction::Fill,
            } => Some(id),
            _ => None,
        }
    }
}

/// What the card picker shows. It has a type of its own, so a login can't
/// get into a list of cards, or a card into a list of logins.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CardPickerRequest {
    /// Host of the tab, as shown to the user (punycode for IDNs).
    pub tab_host: String,
    /// Host of the field's frame, only if it isn't the tab's.
    pub frame_host: Option<String>,
    pub cards: Vec<CardMeta>,
    /// Markers such as "Site not confirmed".
    pub notes: Vec<String>,
    /// Why `cards` is empty: none in the vault, or a client without cards.
    pub empty_reason: Option<String>,
}

impl CardPickerRequest {
    pub fn title(&self) -> String {
        format!("Fill a card on {}", self.tab_host)
    }

    /// The notes to show, with the other site's frame first.
    pub fn shown_notes(&self) -> Vec<String> {
        self.frame_host
            .iter()
            .map(|h| format!("Payment field from {h}"))
            .chain(self.notes.iter().cloned())
            .collect()
    }

    /// What to say when there are no cards to list.
    pub fn empty_text(&self) -> &str {
        self.empty_reason
            .as_deref()
            .unwrap_or("No cards in the vault")
    }
}

pub trait Picker {
    fn pick(&self, request: &PickerRequest) -> PickerChoice;
    /// Lets the user pick a card: its entry ID, or `None` if they closed the
    /// picker. No row is preselected, and there is nothing to copy.
    fn pick_card(&self, request: &CardPickerRequest) -> Option<String>;
    /// Asks a yes/no question; `true` only on an explicit yes.
    fn confirm(&self, message: &str) -> bool;
}
