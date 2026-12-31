//! The engine's `Platform` on macOS.

use std::time::{Duration, Instant};

use objc2_app_kit::{NSRunningApplication, NSWorkspace};
use wardenfill_core::context::Browser;
use wardenfill_core::platform::{AppId, FocusedElement, FocusedField, Platform, ScriptUrl, Signer};

use crate::{ax, keys, notice, osascript, pasteboard, script};

pub struct MacPlatform {
    /// Pause after each typed character.
    pub per_char: Duration,
    signers: crate::signer::SignerCache,
}

impl Default for MacPlatform {
    fn default() -> Self {
        Self {
            per_char: Duration::from_millis(3),
            signers: Default::default(),
        }
    }
}

pub fn frontmost_app() -> Option<AppId> {
    let ws = NSWorkspace::sharedWorkspace();
    let app = ws.frontmostApplication()?;
    Some(AppId {
        bundle_id: app
            .bundleIdentifier()
            .map(|s| s.to_string())
            .unwrap_or_default(),
        pid: app.processIdentifier(),
        name: app
            .localizedName()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "This app".into()),
    })
}

/// Where this Mac keeps the permission to read and control other apps.
pub fn permission_setting() -> &'static str {
    let v = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
    wardenfill_core::platform::permission_setting(v.majorVersion, v.minorVersion)
}

/// The field, if it belongs to the frontmost app.
fn own_field(front: &AppId, field: ax::FieldReport) -> Option<FocusedField> {
    if field.report.pid.is_some_and(|p| p != front.pid) {
        return None;
    }
    Some(FocusedField {
        focus: field.report.focus,
        hints: field.hints,
        content: field.content,
    })
}

impl Platform for MacPlatform {
    fn accessibility_trusted(&self) -> bool {
        ax::trusted()
    }

    fn permission_setting(&self) -> &'static str {
        permission_setting()
    }

    fn focus_read_refused(&self) -> bool {
        frontmost_app().is_some_and(|a| ax::read_refused(a.pid))
    }

    fn frontmost_app(&self) -> Option<AppId> {
        frontmost_app()
    }

    fn focused_element(&self) -> Option<FocusedElement> {
        let front = frontmost_app()?;
        let report = ax::focused(Some(front.pid))?;
        // The focused element must belong to the frontmost app.
        if report.pid.is_some_and(|p| p != front.pid) {
            return None;
        }
        Some(report.focus)
    }

    fn focused_field(&self) -> Option<FocusedField> {
        let front = frontmost_app()?;
        own_field(&front, ax::focused_field_report(Some(front.pid)).ok()?)
    }

    fn password_field(&self) -> Option<FocusedField> {
        let front = frontmost_app()?;
        own_field(&front, ax::password_field_report(Some(front.pid)).ok()?)
    }

    fn script_tab_url(&self, browser: &Browser) -> ScriptUrl {
        let bundle = frontmost_app()
            .map(|a| a.bundle_id)
            .unwrap_or_else(|| browser.bundle_ids[0].to_string());
        script::tab_url(browser, &bundle)
    }

    fn app_signer(&self, app: &AppId) -> Signer {
        self.signers.signer(app.pid)
    }

    fn type_text(&self, text: &str) {
        keys::wait_for_modifiers_released(Duration::from_secs(2));
        keys::type_text(text, self.per_char);
    }

    fn press_tab(&self) {
        keys::wait_for_modifiers_released(Duration::from_secs(2));
        keys::press_tab();
    }

    fn press_return(&self) {
        keys::wait_for_modifiers_released(Duration::from_secs(2));
        keys::press_return();
    }

    fn set_clipboard_concealed(&self, text: &str, clear_after: Duration) {
        pasteboard::set_concealed(text, clear_after);
    }

    fn return_to(&self, app: &AppId) {
        let start = Instant::now();
        let mut asked = false;
        while start.elapsed() < Duration::from_millis(1500) {
            if frontmost_app().is_some_and(|f| f.pid == app.pid) {
                return;
            }
            if !asked && start.elapsed() > Duration::from_millis(300) {
                asked = true;
                if let Some(a) =
                    NSRunningApplication::runningApplicationWithProcessIdentifier(app.pid)
                {
                    #[allow(deprecated)]
                    a.activateWithOptions(objc2_app_kit::NSApplicationActivationOptions::empty());
                }
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    fn notify(&self, message: &str) {
        if notice::available() {
            notice::show(message);
            return;
        }
        let script = format!(
            "display notification {} with title \"wardenfill\"",
            osascript::quote(message)
        );
        if let Err(e) = osascript::run(&script) {
            log::warn!("notification failed: {e:?}");
        }
    }

    fn now(&self) -> Instant {
        Instant::now()
    }

    fn sleep(&self, d: Duration) {
        std::thread::sleep(d);
    }

    fn unix_time(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
}
