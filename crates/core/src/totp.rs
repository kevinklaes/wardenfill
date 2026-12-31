//! TOTP timing (TOTP-011).

use std::time::Duration;

pub const PERIOD: u64 = 30;
/// Don't type a code with fewer than this many seconds left.
pub const MIN_REMAINING: u64 = 3;

/// How long to wait before fetching a code so it doesn't expire while being
/// typed. Zero when there's enough time left.
pub fn wait_before_code(unix_time: u64) -> Duration {
    let remaining = PERIOD - (unix_time % PERIOD);
    if remaining < MIN_REMAINING {
        Duration::from_millis(remaining * 1000 + 200)
    } else {
        Duration::ZERO
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_at_period_edge() {
        assert_eq!(wait_before_code(29), Duration::from_millis(1200));
        assert_eq!(wait_before_code(28), Duration::from_millis(2200));
        assert_eq!(wait_before_code(27), Duration::ZERO);
        assert_eq!(wait_before_code(30), Duration::ZERO);
    }
}
