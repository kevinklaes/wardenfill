//! Reading the focused element through the Accessibility API.

use std::ffi::c_void;
use std::ptr;

use accessibility_sys::{
    kAXErrorAPIDisabled, kAXErrorSuccess, kAXTrustedCheckOptionPrompt, AXIsProcessTrusted,
    AXIsProcessTrustedWithOptions, AXUIElementCopyAttributeValue, AXUIElementCreateApplication,
    AXUIElementCreateSystemWide, AXUIElementGetPid, AXUIElementGetTypeID, AXUIElementRef,
    AXUIElementSetAttributeValue, AXUIElementSetMessagingTimeout,
};
use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use core_foundation::url::CFURL;
use core_foundation_sys::base::{CFGetTypeID, CFHash, CFRelease, CFTypeRef};
use wardenfill_core::card::FieldHints;
use wardenfill_core::platform::{FieldContent, FieldKind, FocusedElement};

/// An owned Accessibility element.
pub struct Element(AXUIElementRef);

impl Drop for Element {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0 as CFTypeRef) }
    }
}

impl Element {
    pub fn system_wide() -> Self {
        let e = unsafe { AXUIElementCreateSystemWide() };
        unsafe { AXUIElementSetMessagingTimeout(e, 0.5) };
        Self(e)
    }

    /// The application element of a process.
    pub fn application(pid: i32) -> Self {
        let e = unsafe { AXUIElementCreateApplication(pid) };
        unsafe { AXUIElementSetMessagingTimeout(e, 1.0) };
        Self(e)
    }

    /// Copies an attribute, returning the AX error code on failure.
    pub fn copy_attr_err(&self, name: &str) -> Result<CFType, i32> {
        let key = CFString::new(name);
        let mut value: CFTypeRef = ptr::null();
        let err =
            unsafe { AXUIElementCopyAttributeValue(self.0, key.as_concrete_TypeRef(), &mut value) };
        if err != kAXErrorSuccess {
            return Err(err);
        }
        if value.is_null() {
            return Err(-25212); // kAXErrorNoValue
        }
        Ok(unsafe { CFType::wrap_under_create_rule(value) })
    }

    fn copy_attr(&self, name: &str) -> Option<CFType> {
        self.copy_attr_err(name).ok()
    }

    /// Like `element`, but returns the AX error code on failure.
    pub fn element_err(&self, name: &str) -> Result<Element, i32> {
        let v = self.copy_attr_err(name)?;
        let r = v.as_CFTypeRef();
        if unsafe { CFGetTypeID(r) } != unsafe { AXUIElementGetTypeID() } {
            return Err(-25201); // not an element
        }
        unsafe { core_foundation_sys::base::CFRetain(r) };
        Ok(Element(r as AXUIElementRef))
    }

    pub fn string(&self, name: &str) -> Option<String> {
        self.copy_attr(name)?
            .downcast_into::<CFString>()
            .map(|s| s.to_string())
    }

    /// Like `string`, but `None` if there is nothing to read in it.
    fn text(&self, name: &str) -> Option<String> {
        self.string(name).filter(|s| !s.trim().is_empty())
    }

    pub fn element(&self, name: &str) -> Option<Element> {
        let v = self.copy_attr(name)?;
        let r = v.as_CFTypeRef();
        if unsafe { CFGetTypeID(r) } != unsafe { AXUIElementGetTypeID() } {
            return None;
        }
        // Keep a +1 reference for our wrapper.
        unsafe { core_foundation_sys::base::CFRetain(r) };
        Some(Element(r as AXUIElementRef))
    }

    /// `AXURL` comes back as a CFURL (sometimes a string).
    pub fn url(&self, name: &str) -> Option<String> {
        let v = self.copy_attr(name)?;
        if let Some(u) = v.clone().downcast_into::<CFURL>() {
            return Some(u.get_string().to_string());
        }
        v.downcast_into::<CFString>().map(|s| s.to_string())
    }

    pub fn hash(&self) -> u64 {
        unsafe { CFHash(self.0 as CFTypeRef) as u64 }
    }

    pub fn pid(&self) -> Option<i32> {
        let mut pid = 0;
        (unsafe { AXUIElementGetPid(self.0, &mut pid) } == kAXErrorSuccess).then_some(pid)
    }

    pub fn role(&self) -> Option<String> {
        self.string("AXRole")
    }

    pub fn subrole(&self) -> Option<String> {
        self.string("AXSubrole")
    }

    pub fn raw(&self) -> *const c_void {
        self.0 as *const c_void
    }
}

pub fn trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// Asks macOS to show its Accessibility prompt if the app isn't trusted yet.
pub fn prompt_for_trust() -> bool {
    let key = unsafe { CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt) };
    let dict =
        CFDictionary::from_CFType_pairs(&[(key.as_CFType(), CFBoolean::true_value().as_CFType())]);
    unsafe { AXIsProcessTrustedWithOptions(dict.as_concrete_TypeRef()) }
}

const OTP_WORDS: &[&str] = &[
    "one-time",
    "one time",
    "otp",
    "2fa",
    "two-factor",
    "verification",
    "security code",
    "authenticator",
    "totp",
    "code",
];

/// How far up from the focused element to look for its web areas and window.
/// Payment pages can nest deeply; a walk that ends early sees only part of
/// the page (`FocusedElement::reached_window`).
const MAX_ANCESTORS: usize = 400;

fn field_kind(role: Option<&str>, subrole: Option<&str>) -> FieldKind {
    if subrole == Some("AXSecureTextField") || role == Some("AXSecureTextField") {
        return FieldKind::Secure;
    }
    match role {
        Some("AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField") => FieldKind::Text,
        _ => FieldKind::Other,
    }
}

/// Everything known about the focused element, plus the raw details the
/// probe prints.
#[derive(Debug, Clone)]
pub struct FocusReport {
    pub focus: FocusedElement,
    pub pid: Option<i32>,
    pub role: Option<String>,
    pub subrole: Option<String>,
    /// Roles from the focused element up to the window.
    pub ancestry: Vec<String>,
    /// Every web area on the way up, innermost first.
    pub web_area_urls: Vec<Option<String>>,
}

/// The same with what the page says about the element.
pub struct FieldReport {
    pub report: FocusReport,
    pub hints: FieldHints,
    pub content: FieldContent,
}

/// Names for the AX error codes a probe is likely to see.
pub fn error_name(code: i32) -> &'static str {
    match code {
        -25200 => "failure",
        -25201 => "illegal argument",
        -25202 => "invalid element",
        -25204 => "cannot complete (the app didn't answer in time)",
        -25205 => "attribute unsupported",
        -25211 => "API disabled (Accessibility permission missing)",
        -25212 => "no value",
        _ => "other",
    }
}

/// The focused element: asked of the app first (more reliable for
/// browsers), then system-wide. On failure, the AX error code of each try.
/// Chromium-based browsers and Electron apps (Chrome, Edge, Brave, Arc,
/// Slack, Discord, VS Code, ...) only build their web accessibility tree
/// once a client turns on `AXManualAccessibility`; other apps ignore it.
/// Done once per process, with a short wait for the tree to appear.
fn enable_manual_accessibility(pid: i32) {
    static DONE: std::sync::Mutex<Vec<i32>> = std::sync::Mutex::new(Vec::new());
    let Ok(mut done) = DONE.lock() else { return };
    if done.contains(&pid) {
        return;
    }
    done.push(pid);
    let app = Element::application(pid);
    let key = CFString::new("AXManualAccessibility");
    let set = unsafe {
        AXUIElementSetAttributeValue(
            app.0,
            key.as_concrete_TypeRef(),
            CFBoolean::true_value().as_CFTypeRef(),
        )
    };
    if set == kAXErrorSuccess {
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

pub fn focused_element(pid: Option<i32>) -> Result<Element, Vec<(&'static str, i32)>> {
    let mut errors = Vec::new();
    if let Some(pid) = pid {
        enable_manual_accessibility(pid);
    }
    if let Some(pid) = pid {
        match Element::application(pid).element_err("AXFocusedUIElement") {
            Ok(e) => return Ok(e),
            Err(c) => errors.push(("the app", c)),
        }
    }
    match Element::system_wide().element_err("AXFocusedUIElement") {
        Ok(e) => return Ok(e),
        Err(c) => errors.push(("system-wide", c)),
    }
    // Some browsers only build their web accessibility tree once a client
    // asks for it. `AXManualAccessibility` is the documented switch for
    // Chromium-based apps and is ignored where unsupported.
    if let Some(pid) = pid {
        let app = Element::application(pid);
        let key = CFString::new("AXManualAccessibility");
        let set = unsafe {
            AXUIElementSetAttributeValue(
                app.0,
                key.as_concrete_TypeRef(),
                CFBoolean::true_value().as_CFTypeRef(),
            )
        };
        if set == kAXErrorSuccess {
            std::thread::sleep(std::time::Duration::from_millis(300));
            match app.element_err("AXFocusedUIElement") {
                Ok(e) => return Ok(e),
                Err(c) => errors.push(("the app after enabling its accessibility tree", c)),
            }
        } else {
            errors.push(("enabling the app's accessibility tree", set));
        }
    }
    Err(errors)
}

/// macOS answers "API disabled" for the focused element of `pid`, or for
/// anything between it and its window. With access to chosen apps only
/// (macOS 27.3), that is how a browser's page process says no while the
/// browser itself says yes.
pub fn read_refused(pid: i32) -> bool {
    let mut next = Element::application(pid).element_err("AXFocusedUIElement");
    for _ in 0..80 {
        let el = match next {
            Ok(el) => el,
            Err(code) => return code == kAXErrorAPIDisabled,
        };
        if el.copy_attr_err("AXRole").err() == Some(kAXErrorAPIDisabled) {
            return true;
        }
        next = el.element_err("AXParent");
    }
    false
}

pub fn focused(pid: Option<i32>) -> Option<FocusReport> {
    focused_report(pid).ok()
}

pub fn focused_report(pid: Option<i32>) -> Result<FocusReport, Vec<(&'static str, i32)>> {
    Ok(report(&focused_element(pid)?))
}

/// The focused element with its hints and whether it is empty, all of one
/// element.
pub fn focused_field_report(pid: Option<i32>) -> Result<FieldReport, Vec<(&'static str, i32)>> {
    field_report(pid, content)
}

/// The same for saving a login. What is in the field is never asked for,
/// only how many characters it has. That holds for every field, because a
/// page can show a password in a plain one.
pub fn password_field_report(pid: Option<i32>) -> Result<FieldReport, Vec<(&'static str, i32)>> {
    field_report(pid, |el| content_by_count(|name| el.copy_attr(name)))
}

fn field_report(
    pid: Option<i32>,
    content: impl Fn(&Element) -> FieldContent,
) -> Result<FieldReport, Vec<(&'static str, i32)>> {
    let el = focused_element(pid)?;
    let report = report(&el);
    // Only a field to type into: a dropdown's value is its choice.
    let content = match report.focus.kind {
        FieldKind::Text | FieldKind::Secure => content(&el),
        FieldKind::Other => FieldContent::Unknown,
    };
    Ok(FieldReport {
        report,
        hints: hints(&el),
        content,
    })
}

fn report(el: &Element) -> FocusReport {
    let role = el.role();
    let subrole = el.subrole();
    let kind = field_kind(role.as_deref(), subrole.as_deref());

    let label: String = [
        "AXTitle",
        "AXPlaceholderValue",
        "AXDescription",
        "AXHelp",
        "AXIdentifier",
    ]
    .iter()
    .filter_map(|a| el.string(a))
    .collect::<Vec<_>>()
    .join(" ")
    .to_lowercase();
    let looks_like_otp = kind == FieldKind::Text && OTP_WORDS.iter().any(|w| label.contains(w));

    let mut ancestry = Vec::new();
    let mut web_area_urls = Vec::new();
    let mut window_token = el.element("AXWindow").map(|w| w.hash()).unwrap_or(0);
    let mut page_token = None;
    let mut reached_window = false;
    let mut all_roles_read = true;
    let mut cur = el.element("AXParent");
    // The focused element itself can be a web area (focus on the page).
    if role.as_deref() == Some("AXWebArea") {
        web_area_urls.push(el.url("AXURL"));
        page_token = Some(el.hash());
    }
    for _ in 0..MAX_ANCESTORS {
        let Some(node) = cur else { break };
        let role = node.role();
        // Without its role this could be a web area, so the way isn't whole.
        all_roles_read &= role.is_some();
        let r = role.unwrap_or_default();
        if r == "AXWebArea" {
            web_area_urls.push(node.url("AXURL"));
            page_token = Some(node.hash());
        }
        if r == "AXWindow" {
            reached_window = all_roles_read;
            if window_token == 0 {
                window_token = node.hash();
            }
            ancestry.push(r);
            break;
        }
        ancestry.push(r);
        cur = node.element("AXParent");
    }

    let in_web_content = !web_area_urls.is_empty();
    let document_url = web_area_urls.first().cloned().flatten();
    let top_document_url = web_area_urls.last().cloned().flatten();
    FocusReport {
        focus: FocusedElement {
            token: el.hash(),
            window_token,
            kind,
            in_web_content,
            document_url,
            top_document_url,
            looks_like_otp,
            web_area_urls: web_area_urls.clone(),
            reached_window,
            page_token,
            dropdown: role.as_deref() == Some("AXPopUpButton"),
        },
        pid: el.pid(),
        role,
        subrole,
        ancestry,
        web_area_urls,
    }
}

fn hints(el: &Element) -> FieldHints {
    let mut labels: Vec<String> = ["AXTitle", "AXDescription"]
        .iter()
        .filter_map(|a| el.text(a))
        .collect();
    if let Some(label) = el.element("AXTitleUIElement") {
        labels.extend(label.text("AXTitle"));
        static_texts(&label, 4, &mut labels);
    }
    FieldHints {
        labels,
        placeholder: el.text("AXPlaceholderValue"),
        dom_id: el
            .text("AXDOMIdentifier")
            .or_else(|| el.text("AXIdentifier")),
        help: el.text("AXHelp"),
        autocomplete: el.text("AXAutocompleteValue"),
        groups: group_names(el),
    }
}

/// The texts inside a label. A label can be around its field, so nothing
/// inside a field is read: there the text is what somebody typed.
fn static_texts(el: &Element, depth: usize, out: &mut Vec<String>) {
    const MOST: usize = 20;
    let Some(role) = el.role() else { return };
    if role == "AXStaticText" {
        out.extend(el.text("AXValue"));
        return;
    }
    if depth == 0 || field_kind(Some(&role), el.subrole().as_deref()) != FieldKind::Other {
        return;
    }
    for child in el.children().iter().take(MOST) {
        if out.len() >= MOST {
            return;
        }
        static_texts(child, depth - 1, out);
    }
}

/// Titles and descriptions of the groups between the field and its own web
/// area.
fn group_names(el: &Element) -> Vec<String> {
    let mut names = Vec::new();
    let mut cur = el.element("AXParent");
    for _ in 0..MAX_ANCESTORS {
        let Some(node) = cur else { break };
        match node.role().as_deref() {
            Some("AXWebArea" | "AXWindow") => break,
            Some("AXGroup") => {
                names.extend(node.text("AXTitle"));
                names.extend(node.text("AXDescription"));
            }
            _ => {}
        }
        cur = node.element("AXParent");
    }
    names
}

fn char_count(value: Option<CFType>) -> Option<i64> {
    value?.downcast_into::<CFNumber>()?.to_i64()
}

/// Whether a field is empty, by its number of characters alone. `read` gets
/// the name of every attribute that is asked for.
fn content_by_count(read: impl Fn(&str) -> Option<CFType>) -> FieldContent {
    measure(char_count(read("AXNumberOfCharacters")), None, None)
}

fn content(el: &Element) -> FieldContent {
    let count = char_count(el.copy_attr("AXNumberOfCharacters"));
    if count == Some(0) {
        return FieldContent::Empty;
    }
    let text = |name| el.copy_attr(name)?.downcast_into::<CFString>();
    measure(
        count,
        text("AXValue").as_ref(),
        text("AXPlaceholderValue").as_ref(),
    )
}

/// Measures and compares the system's own strings: what is in the field
/// never becomes a Rust string.
fn measure(
    count: Option<i64>,
    value: Option<&CFString>,
    placeholder: Option<&CFString>,
) -> FieldContent {
    let length = count.or_else(|| value.map(|v| v.char_len() as i64));
    match length {
        None => FieldContent::Unknown,
        Some(0) => FieldContent::Empty,
        // A browser can report the placeholder as the content.
        Some(_) if value.is_some() && value == placeholder => FieldContent::Empty,
        Some(_) => FieldContent::HasText,
    }
}

impl Element {
    fn children(&self) -> Vec<Element> {
        let Some(v) = self.copy_attr("AXChildren") else {
            return Vec::new();
        };
        let Some(arr) = v.downcast_into::<core_foundation::array::CFArray>() else {
            return Vec::new();
        };
        arr.iter()
            .filter_map(|item| {
                let r = *item as CFTypeRef;
                if r.is_null() {
                    return None;
                }
                if unsafe { CFGetTypeID(r) } != unsafe { AXUIElementGetTypeID() } {
                    return None;
                }
                unsafe { core_foundation_sys::base::CFRetain(r) };
                Some(Element(r as AXUIElementRef))
            })
            .collect()
    }

    fn ax_value(&self, name: &str, kind: u32, out: *mut c_void) -> bool {
        let Some(v) = self.copy_attr(name) else {
            return false;
        };
        unsafe {
            accessibility_sys::AXValueGetValue(
                v.as_CFTypeRef() as accessibility_sys::AXValueRef,
                kind,
                out,
            )
        }
    }

    /// The element's centre on screen (top-left origin), from AXPosition and
    /// AXSize.
    pub fn centre(&self) -> Option<(f64, f64)> {
        let mut pos = core_graphics::geometry::CGPoint::new(0.0, 0.0);
        let mut size = core_graphics::geometry::CGSize::new(0.0, 0.0);
        let ok = self.ax_value(
            "AXPosition",
            accessibility_sys::kAXValueTypeCGPoint,
            &mut pos as *mut _ as *mut c_void,
        ) && self.ax_value(
            "AXSize",
            accessibility_sys::kAXValueTypeCGSize,
            &mut size as *mut _ as *mut c_void,
        );
        (ok && size.width > 0.0 && size.height > 0.0)
            .then_some((pos.x + size.width / 2.0, pos.y + size.height / 2.0))
    }
}

/// The first text field that sits inside a frame (a web area within a web
/// area) in the front window of `pid`. The Mac checks click it to test fills
/// inside iframes without a person.
pub fn first_text_field_in_frame(pid: i32) -> Option<Element> {
    enable_manual_accessibility(pid);
    let window = Element::application(pid).element("AXFocusedWindow")?;
    // (element, number of web areas above and including it)
    let mut queue = std::collections::VecDeque::from([(window, 0u32)]);
    let mut visited = 0;
    while let Some((el, depth)) = queue.pop_front() {
        visited += 1;
        if visited > 20_000 {
            return None;
        }
        let role = el.role();
        let depth = depth + u32::from(role.as_deref() == Some("AXWebArea"));
        if depth >= 2 && matches!(role.as_deref(), Some("AXTextField")) {
            return Some(el);
        }
        for c in el.children() {
            queue.push_back((c, depth));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(
            field_kind(Some("AXTextField"), Some("AXSecureTextField")),
            FieldKind::Secure
        );
        assert_eq!(field_kind(Some("AXTextField"), None), FieldKind::Text);
        assert_eq!(field_kind(Some("AXButton"), None), FieldKind::Other);
    }

    #[test]
    fn saving_asks_for_the_number_of_characters_and_never_for_the_value() {
        for (count, expected) in [
            (Some(0), FieldContent::Empty),
            (Some(9), FieldContent::HasText),
            (None, FieldContent::Unknown),
        ] {
            let asked = std::cell::RefCell::new(Vec::new());
            let content = content_by_count(|name| {
                asked.borrow_mut().push(name.to_owned());
                match name {
                    "AXNumberOfCharacters" => count.map(|n: i64| CFNumber::from(n).as_CFType()),
                    // There would be an answer, if somebody asked.
                    _ => Some(CFString::new("").as_CFType()),
                }
            });
            assert_eq!(content, expected, "count {count:?}");
            assert_eq!(*asked.borrow(), ["AXNumberOfCharacters"]);
        }
    }

    #[test]
    fn content_is_measured_from_the_count_or_the_value() {
        let text = CFString::new("9999 0000");
        let hint = CFString::new("Card number");
        let none = CFString::new("");
        for (count, value, placeholder, expected) in [
            (Some(0), None, None, FieldContent::Empty),
            (Some(9), None, None, FieldContent::HasText),
            (Some(9), Some(&text), Some(&hint), FieldContent::HasText),
            (None, Some(&none), Some(&hint), FieldContent::Empty),
            (None, Some(&text), None, FieldContent::HasText),
            // The placeholder reported as the content.
            (Some(11), Some(&hint), Some(&hint), FieldContent::Empty),
            (None, Some(&hint), Some(&hint), FieldContent::Empty),
            // The browser says nothing: not the same as empty.
            (None, None, None, FieldContent::Unknown),
            (None, None, Some(&hint), FieldContent::Unknown),
        ] {
            assert_eq!(
                measure(count, value, placeholder),
                expected,
                "count {count:?}, value {}, placeholder {}",
                value.is_some(),
                placeholder.is_some()
            );
        }
    }
}
