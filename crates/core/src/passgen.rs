//! Generated passwords (spec: login-save).

use std::ops::RangeInclusive;

use zeroize::Zeroizing;

/// The lengths that can be chosen.
pub const LENGTHS: RangeInclusive<usize> = 8..=64;
/// The length that the window starts with.
pub const DEFAULT_LENGTH: usize = 20;

const LOWER: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const UPPER: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &[u8] = b"0123456789";
const SYMBOLS: &[u8] = b"!@#$%&*-_=+?";

/// Calls to the random source before it counts as broken. One call is
/// usually enough, and a working source never needs anywhere near as many.
const MOST_CALLS: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PassgenError {
    #[error("The password's length has to be from 8 to 64 characters.")]
    Length,
    #[error("The system gave no random numbers, so no password was made.")]
    NoRandomness,
}

/// A password from the system's secure random source, with at least one
/// lower-case letter, upper-case letter, digit and, with `symbols`, symbol.
pub fn generate(length: usize, symbols: bool) -> Result<Zeroizing<String>, PassgenError> {
    generate_from(length, symbols, |bytes| {
        getrandom::fill(bytes).map_err(|_| PassgenError::NoRandomness)
    })
}

fn generate_from(
    length: usize,
    symbols: bool,
    mut fill: impl FnMut(&mut [u8]) -> Result<(), PassgenError>,
) -> Result<Zeroizing<String>, PassgenError> {
    if !LENGTHS.contains(&length) {
        return Err(PassgenError::Length);
    }
    let groups: &[&[u8]] = &[LOWER, UPPER, DIGITS, SYMBOLS];
    let groups = if symbols { groups } else { &groups[..3] };
    let alphabet = groups.concat();
    // A byte from here on would make the first characters more likely.
    let limit = 256 - 256 % alphabet.len();

    let mut bytes = Zeroizing::new([0u8; 64]);
    // Room from the start: a buffer that grows leaves a copy behind.
    let mut out = Zeroizing::new(String::with_capacity(length));
    for _ in 0..MOST_CALLS {
        fill(&mut bytes[..])?;
        for byte in bytes.iter().map(|b| usize::from(*b)) {
            if byte >= limit {
                continue;
            }
            out.push(char::from(alphabet[byte % alphabet.len()]));
            if out.len() < length {
                continue;
            }
            if groups
                .iter()
                .all(|group| out.bytes().any(|b| group.contains(&b)))
            {
                return Ok(out);
            }
            // Putting the missing group in somewhere would make some
            // passwords more likely, so all of it is drawn again.
            out.clear();
        }
    }
    Err(PassgenError::NoRandomness)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANY: usize = 10_000;

    fn has(password: &str, group: &[u8]) -> bool {
        password.bytes().any(|b| group.contains(&b))
    }

    #[test]
    fn save_030_generated_passwords_have_the_length_and_every_group() {
        for length in [8, 9, DEFAULT_LENGTH, 63, 64] {
            for _ in 0..MANY {
                let password = generate(length, true).unwrap();
                assert_eq!(password.chars().count(), length);
                for group in [LOWER, UPPER, DIGITS, SYMBOLS] {
                    assert!(has(&password, group), "a group is missing at {length}");
                }
                assert!(password.bytes().all(|b| [LOWER, UPPER, DIGITS, SYMBOLS]
                    .iter()
                    .any(|group| group.contains(&b))));
            }
        }
        for length in [0, 7, 65, usize::MAX] {
            assert_eq!(generate(length, true).err(), Some(PassgenError::Length));
        }
    }

    #[test]
    fn save_031_without_symbols_there_are_letters_and_digits_only() {
        for length in [8, DEFAULT_LENGTH, 64] {
            for _ in 0..MANY {
                let password = generate(length, false).unwrap();
                assert_eq!(password.chars().count(), length);
                assert!(password.bytes().all(|b| b.is_ascii_alphanumeric()));
                for group in [LOWER, UPPER, DIGITS] {
                    assert!(has(&password, group), "a group is missing at {length}");
                }
            }
        }
    }

    #[test]
    fn passwords_differ_and_use_every_character() {
        let mut seen = std::collections::HashSet::new();
        let mut used = std::collections::HashSet::new();
        for _ in 0..1000 {
            let password = generate(DEFAULT_LENGTH, true).unwrap();
            used.extend(password.bytes());
            assert!(seen.insert(password.to_string()), "the same one twice");
        }
        assert_eq!(used.len(), 26 + 26 + 10 + 12);
    }

    #[test]
    fn a_byte_that_would_favour_some_characters_is_passed_over() {
        // 255 % 74 would be one of the first characters.
        let mut calls = 0;
        let password = generate_from(8, true, |bytes| {
            calls += 1;
            bytes.fill(255);
            if calls == 2 {
                bytes[..8].copy_from_slice(&[0, 26, 52, 62, 0, 26, 52, 62]);
            }
            Ok(())
        });
        assert_eq!(password.unwrap().as_str(), "aA0!aA0!");
    }

    #[test]
    fn a_password_without_every_group_is_drawn_again_as_a_whole() {
        let password = generate_from(8, true, |bytes| {
            bytes[..8].fill(0);
            bytes[8..16].copy_from_slice(&[1, 27, 53, 63, 1, 27, 53, 63]);
            Ok(())
        });
        assert_eq!(password.unwrap().as_str(), "bB1@bB1@");
    }

    #[test]
    fn without_randomness_there_is_no_password() {
        let failed = generate_from(20, true, |_| Err(PassgenError::NoRandomness));
        assert_eq!(failed.err(), Some(PassgenError::NoRandomness));
        // A source that always says the same ends too.
        for stuck in [0, 255] {
            let failed = generate_from(20, true, |bytes| {
                bytes.fill(stuck);
                Ok(())
            });
            assert_eq!(failed.err(), Some(PassgenError::NoRandomness));
        }
    }

    #[test]
    fn a_source_that_fails_halfway_gives_no_password() {
        // The bytes before the error would be enough for a password.
        let mut calls = 0;
        let failed = generate_from(8, true, |bytes| {
            calls += 1;
            bytes[..32].copy_from_slice(&[0, 26, 52, 62].repeat(8));
            Err(PassgenError::NoRandomness)
        });
        assert_eq!(failed.err(), Some(PassgenError::NoRandomness));
        assert_eq!(calls, 1, "it was asked again after an error");
    }

    #[test]
    fn a_source_that_fails_later_gives_no_part_of_a_password() {
        let mut calls = 0;
        let failed = generate_from(8, true, |bytes| {
            calls += 1;
            bytes.fill(255);
            bytes[..4].copy_from_slice(&[0, 26, 52, 62]);
            if calls == 1 {
                Ok(())
            } else {
                Err(PassgenError::NoRandomness)
            }
        });
        assert_eq!(failed.err(), Some(PassgenError::NoRandomness));
        assert_eq!(calls, 2);
    }

    #[test]
    fn the_message_says_that_no_password_was_made() {
        assert_eq!(
            PassgenError::NoRandomness.to_string(),
            "The system gave no random numbers, so no password was made."
        );
    }
}
