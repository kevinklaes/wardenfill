//! Who signed a running app (spec: native-apps NATIVE-020…022).
//!
//! The Security framework checks the running process: its signature is
//! valid and who made it. That takes milliseconds. `codesign` on the app's
//! bundle (which re-hashes the whole app and can take seconds for a large
//! browser) is only the fallback when that check can't be made.

use std::collections::HashMap;
use std::process::Command;
use std::sync::Mutex;

use objc2_app_kit::NSRunningApplication;
use wardenfill_core::platform::Signer;

/// Parses `codesign -dv --verbose=2` output (it writes to stderr).
pub fn parse_codesign(out: &str) -> Signer {
    if out.contains("code object is not signed") {
        return Signer::Unsigned;
    }
    if out.lines().any(|l| l.trim() == "Signature=adhoc") {
        return Signer::AdHoc;
    }
    let team = out
        .lines()
        .find_map(|l| l.trim().strip_prefix("TeamIdentifier="))
        .map(str::trim)
        .filter(|t| !t.is_empty() && *t != "not set");
    if let Some(t) = team {
        return Signer::Team(t.to_string());
    }
    if out
        .lines()
        .any(|l| l.trim() == "Authority=Software Signing")
    {
        return Signer::Apple;
    }
    Signer::Unknown("no team identifier".into())
}

fn bundle_path(pid: i32) -> Option<String> {
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?;
    let url = app.bundleURL().or_else(|| app.executableURL())?;
    url.path().map(|p| p.to_string())
}

/// Where an installed app with this bundle id lives, from Launch Services.
pub fn app_path_for_bundle_id(bundle_id: &str) -> Option<String> {
    let ws = objc2_app_kit::NSWorkspace::sharedWorkspace();
    let id = objc2_foundation::NSString::from_str(bundle_id);
    let url = ws.URLForApplicationWithBundleIdentifier(&id)?;
    url.path().map(|p| p.to_string())
}

/// Checks the signature is valid, then reads who made it.
pub fn signer_of_path(path: &str) -> Signer {
    match Command::new("/usr/bin/codesign")
        .args(["--verify", "--no-strict", path])
        .output()
    {
        Ok(o) if o.status.success() => {}
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr);
            if err.contains("not signed") {
                return Signer::Unsigned;
            }
            return Signer::Unknown(format!(
                "signature not valid: {}",
                err.lines().last().unwrap_or("").trim()
            ));
        }
        Err(e) => return Signer::Unknown(e.to_string()),
    }
    match Command::new("/usr/bin/codesign")
        .args(["-dv", "--verbose=2", path])
        .output()
    {
        Ok(o) => parse_codesign(&format!(
            "{}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        )),
        Err(e) => Signer::Unknown(e.to_string()),
    }
}

mod sec {
    use std::ffi::c_void;

    use core_foundation::base::{CFType, TCFType};
    use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
    use core_foundation::number::CFNumber;
    use core_foundation::string::{CFString, CFStringRef};
    use core_foundation_sys::base::CFRelease;
    use wardenfill_core::platform::Signer;

    type SecRef = *const c_void;

    const ERR_UNSIGNED: i32 = -67062; // errSecCSUnsigned
    const SIGNING_INFORMATION: u32 = 1 << 1; // kSecCSSigningInformation
    const ADHOC: u32 = 0x0002; // kSecCodeSignatureAdhoc

    #[link(name = "Security", kind = "framework")]
    extern "C" {
        static kSecGuestAttributePid: CFStringRef;
        static kSecCodeInfoTeamIdentifier: CFStringRef;
        static kSecCodeInfoFlags: CFStringRef;
        fn SecCodeCopyGuestWithAttributes(
            host: SecRef,
            attributes: CFDictionaryRef,
            flags: u32,
            guest: *mut SecRef,
        ) -> i32;
        fn SecCodeCheckValidity(code: SecRef, flags: u32, requirement: SecRef) -> i32;
        fn SecCodeCopySigningInformation(
            code: SecRef,
            flags: u32,
            info: *mut CFDictionaryRef,
        ) -> i32;
        fn SecRequirementCreateWithString(text: CFStringRef, flags: u32, req: *mut SecRef) -> i32;
    }

    struct Owned(SecRef);
    impl Drop for Owned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) };
            }
        }
    }

    /// `None` when the check couldn't be made (then `codesign` is tried).
    pub fn signer_of_pid(pid: i32) -> Option<Signer> {
        unsafe {
            let key = CFString::wrap_under_get_rule(kSecGuestAttributePid);
            let attrs = CFDictionary::from_CFType_pairs(&[(
                key.as_CFType(),
                CFNumber::from(pid).as_CFType(),
            )]);
            let mut code: SecRef = std::ptr::null();
            if SecCodeCopyGuestWithAttributes(
                std::ptr::null(),
                attrs.as_concrete_TypeRef(),
                0,
                &mut code,
            ) != 0
                || code.is_null()
            {
                return None;
            }
            let code = Owned(code);
            match SecCodeCheckValidity(code.0, 0, std::ptr::null()) {
                0 => {}
                ERR_UNSIGNED => return Some(Signer::Unsigned),
                e => return Some(Signer::Unknown(format!("signature not valid ({e})"))),
            }
            let mut info: CFDictionaryRef = std::ptr::null();
            if SecCodeCopySigningInformation(code.0, SIGNING_INFORMATION, &mut info) != 0
                || info.is_null()
            {
                return None;
            }
            let info: CFDictionary<CFType, CFType> = CFDictionary::wrap_under_create_rule(info);
            let get = |k: CFStringRef| {
                info.find(CFString::wrap_under_get_rule(k).as_CFType())
                    .map(|v| v.clone())
            };
            let flags = get(kSecCodeInfoFlags)
                .and_then(|v| v.downcast::<CFNumber>())
                .and_then(|n| n.to_i64())
                .unwrap_or(0) as u32;
            if flags & ADHOC != 0 {
                return Some(Signer::AdHoc);
            }
            if let Some(team) = get(kSecCodeInfoTeamIdentifier)
                .and_then(|v| v.downcast::<CFString>())
                .map(|s| s.to_string())
                .filter(|t| !t.is_empty())
            {
                return Some(Signer::Team(team));
            }
            // No team: Apple's own apps.
            let mut req: SecRef = std::ptr::null();
            let text = CFString::new("anchor apple");
            if SecRequirementCreateWithString(text.as_concrete_TypeRef(), 0, &mut req) == 0
                && !req.is_null()
            {
                let req = Owned(req);
                if SecCodeCheckValidity(code.0, 0, req.0) == 0 {
                    return Some(Signer::Apple);
                }
            }
            Some(Signer::Unknown("no team identifier".into()))
        }
    }
}

/// Signers by process id, checked once per process.
#[derive(Default)]
pub struct SignerCache(Mutex<HashMap<i32, Signer>>);

impl SignerCache {
    pub fn signer(&self, pid: i32) -> Signer {
        if let Some(s) = self.0.lock().ok().and_then(|m| m.get(&pid).cloned()) {
            return s;
        }
        let s = match sec::signer_of_pid(pid) {
            Some(s) => s,
            None => match bundle_path(pid) {
                Some(p) => signer_of_path(&p),
                None => Signer::Unknown("app location unknown".into()),
            },
        };
        if !matches!(s, Signer::Unknown(_)) {
            if let Ok(mut m) = self.0.lock() {
                m.insert(pid, s.clone());
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses() {
        assert_eq!(
            parse_codesign("Executable=/x\nTeamIdentifier=ABCDE12345\n"),
            Signer::Team("ABCDE12345".into())
        );
        assert_eq!(
            parse_codesign("Authority=Software Signing\nTeamIdentifier=not set\n"),
            Signer::Apple
        );
        assert_eq!(
            parse_codesign("Signature=adhoc\nTeamIdentifier=not set\n"),
            Signer::AdHoc
        );
        assert_eq!(
            parse_codesign("/x: code object is not signed at all\n"),
            Signer::Unsigned
        );
    }
}
