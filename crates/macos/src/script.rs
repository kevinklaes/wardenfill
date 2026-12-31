//! The browser's current-tab URL through AppleScript (cross-check source).

use wardenfill_core::context::Browser;
use wardenfill_core::platform::ScriptUrl;

use crate::osascript::{self, quote, OsaError};

pub fn tab_url(browser: &Browser, bundle_id: &str) -> ScriptUrl {
    let Some(expr) = browser.url_script else {
        return ScriptUrl::Unavailable(format!("{} has no AppleScript tab URL", browser.name));
    };
    let script = format!("tell application id {} to get {}", quote(bundle_id), expr);
    match osascript::run(&script) {
        Ok(s) if s.is_empty() || s == "missing value" => ScriptUrl::Unavailable("no URL".into()),
        Ok(s) => ScriptUrl::Url(s),
        Err(OsaError::NotPermitted) => ScriptUrl::PermissionDenied,
        Err(OsaError::Cancelled) => ScriptUrl::Unavailable("cancelled".into()),
        Err(OsaError::Other(e)) => ScriptUrl::Unavailable(e),
    }
}
