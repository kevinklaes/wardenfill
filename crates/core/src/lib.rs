//! Platform-independent parts of wardenfill.
//!
//! Nothing in this crate talks to macOS or to the vault directly. The
//! platform (Accessibility, AppleScript, key events, clipboard), the vault
//! and the picker are traits, so the whole hotkey → pick → fill flow can be
//! driven by the real macOS adapters in the app and by simulated ones in the
//! acceptance tests.

pub mod apps;
pub mod card;
pub mod context;
pub mod engine;
pub mod fill;
pub mod loghash;
pub mod matching;
pub mod page;
pub mod passgen;
pub mod picker_model;
pub mod platform;
pub mod save;
pub mod save_model;
pub mod settings;
pub mod settings_form;
pub mod totp;
pub mod touchid;
pub mod vault;

pub use engine::{Engine, FillOutcome};
pub use matching::{LoginMeta, MatchType, SavedUri};
pub use page::PageUrl;
