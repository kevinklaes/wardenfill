//! macOS adapters for wardenfill.
//!
//! - [`ax`]: the focused element, its document URL and window, through the
//!   Accessibility API.
//! - [`script`]: the browser's current-tab URL through AppleScript.
//! - [`keys`]: Unicode key events and clicks through CoreGraphics.
//! - [`input_source`]: switching keyboard layouts and input methods.
//! - [`pasteboard`]: concealed clipboard with timed clearing.
//! - [`picker`]: the first picker, built on AppleScript dialogs.
//! - [`notice`]: notifications sent as the app itself.
//! - [`panel`]: the picker panel that replaced it.
//! - [`save_panel`]: the window for saving a login.
//! - [`edit_keys`]: ⌘A, ⌘C, ⌘X and ⌘V in the text fields of the windows.
//! - [`MacPlatform`]: all of the above as the engine's `Platform`.
//!
//! On other operating systems only the platform-independent helpers
//! compile, so the workspace builds and tests everywhere.

#[cfg(target_os = "macos")]
pub mod ax;
#[cfg(target_os = "macos")]
pub mod edit_keys;
#[cfg(target_os = "macos")]
pub mod input_source;
#[cfg(target_os = "macos")]
pub mod keys;
#[cfg(target_os = "macos")]
pub mod notice;
#[cfg(target_os = "macos")]
pub mod panel;
#[cfg(target_os = "macos")]
pub mod pasteboard;
#[cfg(target_os = "macos")]
mod platform;
#[cfg(target_os = "macos")]
pub mod save_panel;
#[cfg(target_os = "macos")]
pub mod script;
#[cfg(target_os = "macos")]
pub mod signer;

pub mod osascript;
pub mod picker;

#[cfg(target_os = "macos")]
pub use platform::{permission_setting, MacPlatform};
