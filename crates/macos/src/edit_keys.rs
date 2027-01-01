//! ⌘A, ⌘C, ⌘X and ⌘V in the text fields of wardenfill's windows.
//!
//! On a Mac the main menu normally sends these keys to the field in focus, but
//! wardenfill has no main menu. So each window with a text field calls [`edit`]
//! from its `performKeyEquivalent:`, before `super`.
//!
//! `in_password` must be true while a password field has the focus: then
//! nothing is copied or cut out of it.

use objc2::runtime::Sel;
use objc2::sel;
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSWindow};

/// What ⌘V, ⌘X, ⌘C and ⌘A do in the field in focus. Nothing is copied out of a
/// password field.
fn edit_action(characters: &str, flags: NSEventModifierFlags, in_password: bool) -> Option<Sel> {
    use NSEventModifierFlags as F;
    if flags.intersection(F::Command | F::Option | F::Control | F::Shift) != F::Command {
        return None;
    }
    // Upper case with Caps Lock.
    match characters.to_lowercase().as_str() {
        "v" => Some(sel!(paste:)),
        "a" => Some(sel!(selectAll:)),
        "x" if !in_password => Some(sel!(cut:)),
        "c" if !in_password => Some(sel!(copy:)),
        _ => None,
    }
}

/// Does what ⌘A, ⌘C, ⌘X or ⌘V means in the field in focus. False if the key is
/// none of them, or if nothing in focus takes it.
pub fn edit(window: &NSWindow, event: &NSEvent, in_password: bool) -> bool {
    let characters = event.characters().map(|c| c.to_string());
    let action = edit_action(
        &characters.unwrap_or_default(),
        event.modifierFlags(),
        in_password,
    );
    match (action, window.firstResponder()) {
        // SAFETY: the actions are standard ones that take a sender.
        (Some(action), Some(field)) => unsafe { field.tryToPerform_with(action, None) },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use NSEventModifierFlags as F;

    use super::*;

    #[test]
    fn edit_shortcuts_reach_the_field() {
        for (key, action) in [
            ("v", sel!(paste:)),
            ("x", sel!(cut:)),
            ("c", sel!(copy:)),
            ("a", sel!(selectAll:)),
        ] {
            assert_eq!(edit_action(key, F::Command, false), Some(action));
            let caps = edit_action(&key.to_uppercase(), F::Command | F::CapsLock, false);
            assert_eq!(caps, Some(action));
            for flags in [
                F::empty(),
                F::Shift,
                F::Command | F::Shift,
                F::Command | F::Option,
                F::Command | F::Control,
            ] {
                assert_eq!(edit_action(key, flags, false), None, "{key}");
            }
        }
        for key in ["", "1", "2", "3", "q", "w", "\r"] {
            assert_eq!(edit_action(key, F::Command, false), None, "{key:?}");
        }
    }

    #[test]
    fn nothing_is_copied_out_of_the_password_field() {
        assert_eq!(edit_action("v", F::Command, true), Some(sel!(paste:)));
        assert_eq!(edit_action("a", F::Command, true), Some(sel!(selectAll:)));
        assert_eq!(edit_action("c", F::Command, true), None);
        assert_eq!(edit_action("x", F::Command, true), None);
    }
}
