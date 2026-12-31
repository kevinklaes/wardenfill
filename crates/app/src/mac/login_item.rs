//! Start at login (spec: menu-bar-app APP-030), through macOS's login item
//! service for the app itself. It works only when wardenfill runs from its
//! app bundle (scripts/bundle-app.sh); a bare binary has no bundle to
//! register.

use objc2_service_management::{SMAppService, SMAppServiceStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginItem {
    /// Running as a bare binary, not from wardenfill.app.
    NotBundled,
    Off,
    On,
    /// Registered, waiting for the user's OK in System Settings.
    NeedsApproval,
    /// macOS can't find the app (moved or deleted).
    NotFound,
}

impl LoginItem {
    pub fn describe(self) -> &'static str {
        match self {
            Self::NotBundled => "not available (run wardenfill.app, made by scripts/bundle-app.sh)",
            Self::Off => "off",
            Self::On => "on",
            Self::NeedsApproval => "waiting for your OK in System Settings > General > Login Items",
            Self::NotFound => "macOS can't find the app; move wardenfill.app to Applications",
        }
    }
}

pub fn running_from_bundle() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(|s| s.contains(".app/Contents/MacOS/")))
        .unwrap_or(false)
}

pub fn status() -> LoginItem {
    if !running_from_bundle() {
        return LoginItem::NotBundled;
    }
    let s = unsafe { SMAppService::mainAppService().status() };
    match s {
        SMAppServiceStatus::Enabled => LoginItem::On,
        SMAppServiceStatus::RequiresApproval => LoginItem::NeedsApproval,
        SMAppServiceStatus::NotFound => LoginItem::NotFound,
        _ => LoginItem::Off,
    }
}

/// Turns start at login on or off, and returns the state macOS reports.
pub fn set(on: bool) -> Result<LoginItem, String> {
    if !running_from_bundle() {
        return Err(LoginItem::NotBundled.describe().into());
    }
    let svc = unsafe { SMAppService::mainAppService() };
    let r = unsafe {
        if on {
            svc.registerAndReturnError()
        } else {
            svc.unregisterAndReturnError()
        }
    };
    r.map_err(|e| e.localizedDescription().to_string())?;
    Ok(status())
}

pub fn open_settings() {
    unsafe { SMAppService::openSystemSettingsLoginItems() };
}

/// `wardenfill login-item [status|on|off]`.
pub fn cli(args: &[String]) -> i32 {
    let r = match args.first().map(String::as_str) {
        None | Some("status") => Ok(status()),
        Some("on") => set(true),
        Some("off") => set(false),
        Some(other) => {
            eprintln!("unknown login-item action {other:?} (status, on or off)");
            return 2;
        }
    };
    match r {
        Ok(s) => {
            println!("Start at login: {}", s.describe());
            0
        }
        Err(e) => {
            eprintln!("Start at login: {e}");
            1
        }
    }
}
