//! Keyboard layouts and input methods (Text Input Sources). The Mac checks
//! switch to a German layout and a Japanese input method to show that a
//! fill types the same characters whatever the keyboard is set to
//! (FILL-030, FILL-031).

use std::ffi::c_void;

use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::{CFString, CFStringRef};
use core_foundation_sys::base::{CFRelease, CFTypeRef};

type Tis = *const c_void;

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    static kTISPropertyInputSourceID: CFStringRef;
    fn TISCopyCurrentKeyboardInputSource() -> Tis;
    fn TISCreateInputSourceList(
        properties: CFDictionaryRef,
        include_all_installed: u8,
    ) -> CFArrayRef;
    fn TISGetInputSourceProperty(source: Tis, key: CFStringRef) -> *const c_void;
    fn TISSelectInputSource(source: Tis) -> i32;
    fn TISEnableInputSource(source: Tis) -> i32;
}

fn id_of(source: Tis) -> Option<String> {
    let p = unsafe { TISGetInputSourceProperty(source, kTISPropertyInputSourceID) };
    (!p.is_null()).then(|| unsafe { CFString::wrap_under_get_rule(p as CFStringRef) }.to_string())
}

/// The id of the keyboard layout or input method in use, such as
/// `com.apple.keylayout.US`.
pub fn current() -> Option<String> {
    let s = unsafe { TISCopyCurrentKeyboardInputSource() };
    if s.is_null() {
        return None;
    }
    let id = id_of(s);
    unsafe { CFRelease(s as CFTypeRef) };
    id
}

fn sources(id: Option<&str>, all_installed: bool) -> Vec<CFType> {
    let filter = id.map(|id| {
        let key = unsafe { CFString::wrap_under_get_rule(kTISPropertyInputSourceID) };
        CFDictionary::from_CFType_pairs(&[(key.as_CFType(), CFString::new(id).as_CFType())])
    });
    let arr = unsafe {
        TISCreateInputSourceList(
            filter
                .as_ref()
                .map_or(std::ptr::null(), |d| d.as_concrete_TypeRef()),
            u8::from(all_installed),
        )
    };
    if arr.is_null() {
        return Vec::new();
    }
    let arr: CFArray<CFType> = unsafe { CFArray::wrap_under_create_rule(arr) };
    arr.iter().map(|s| s.clone()).collect()
}

/// Ids of the enabled layouts and input methods, or of every installed one.
pub fn list(all_installed: bool) -> Vec<String> {
    let mut ids: Vec<String> = sources(None, all_installed)
        .iter()
        .filter_map(|s| id_of(s.as_CFTypeRef()))
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// Turns on (if needed) and switches to the input source with this id.
pub fn select(id: &str) -> Result<(), String> {
    let found = sources(Some(id), true);
    let Some(src) = found.first() else {
        return Err(format!("{id} isn't installed on this Mac"));
    };
    let r = src.as_CFTypeRef();
    unsafe { TISEnableInputSource(r) };
    let status = unsafe { TISSelectInputSource(r) };
    if status != 0 {
        return Err(format!("macOS refused to switch to {id} (error {status})"));
    }
    for _ in 0..20 {
        if current().as_deref() == Some(id) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(format!(
        "asked for {id}, but the keyboard is set to {}",
        current().unwrap_or_else(|| "unknown".into())
    ))
}
