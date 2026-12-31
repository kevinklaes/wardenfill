//! Acceptance test harness for wardenfill.
//!
//! - [`seed`] and [`fixtures`]: a real Vaultwarden account with fixture items.
//! - [`profile`]: an isolated `bwx`/`rbw` profile logged in to that account.
//! - [`sim`]: a simulated browser and picker that implement the engine's
//!   platform traits, so the whole fill flow runs against the real vault
//!   client on any OS. Real-browser runs (Tier B) use the macOS adapters.
//! - [`proxy`]: a TCP proxy that can take the server offline mid-test.

pub mod fixtures;
pub mod memvault;
pub mod profile;
pub mod proxy;
pub mod savevault;
pub mod seed;
pub mod sim;
pub mod totp;
pub mod touchid_standin;

/// Server URL for Tier A tests, from `WARDENFILL_VW_URL`. When unset, the
/// test is skipped, unless `WARDENFILL_REQUIRE_TIER_A=1` (set in CI), in
/// which case it fails.
pub fn server_or_skip(test: &str) -> Option<String> {
    match std::env::var("WARDENFILL_VW_URL") {
        Ok(u) if !u.is_empty() => Some(u.trim_end_matches('/').to_string()),
        _ => {
            if std::env::var("WARDENFILL_REQUIRE_TIER_A").as_deref() == Ok("1") {
                panic!("{test}: WARDENFILL_VW_URL is not set but WARDENFILL_REQUIRE_TIER_A=1");
            }
            eprintln!("{test}: skipped (set WARDENFILL_VW_URL or run `make tier-a`)");
            None
        }
    }
}
