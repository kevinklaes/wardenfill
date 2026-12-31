//! Typing through synthesized key events.
//!
//! Each character is posted as a key-down/key-up pair whose Unicode string is
//! the character, so the result doesn't depend on the keyboard layout or
//! input method (FILL-030/031). Events carry no modifier flags, and typing
//! waits until the user has released the hotkey's modifiers, so a still-held
//! ⌘ can't turn a typed letter into a shortcut.

use std::time::{Duration, Instant};

use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGKeyCode};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

const KEY_TAB: CGKeyCode = 48;
const KEY_RETURN: CGKeyCode = 36;
const HID_SYSTEM_STATE: u32 = 1;
const MODIFIER_MASK: u64 = 0x0002_0000 | 0x0004_0000 | 0x0008_0000 | 0x0010_0000; // shift, ctrl, option, cmd

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceFlagsState(state: u32) -> u64;
}

/// Waits (up to `timeout`) until no modifier key is held. Returns whether
/// the modifiers were released.
pub fn wait_for_modifiers_released(timeout: Duration) -> bool {
    let start = Instant::now();
    loop {
        let flags = unsafe { CGEventSourceFlagsState(HID_SYSTEM_STATE) };
        if flags & MODIFIER_MASK == 0 {
            return true;
        }
        if start.elapsed() > timeout {
            return false;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn source() -> Option<CGEventSource> {
    CGEventSource::new(CGEventSourceStateID::Private).ok()
}

fn post_key(keycode: CGKeyCode, text: Option<&[u16]>) {
    let Some(src) = source() else { return };
    for down in [true, false] {
        let Ok(ev) = CGEvent::new_keyboard_event(src.clone(), keycode, down) else {
            return;
        };
        ev.set_flags(CGEventFlags::CGEventFlagNull);
        if let Some(t) = text {
            ev.set_string_from_utf16_unchecked(t);
        }
        ev.post(CGEventTapLocation::HID);
    }
}

/// Types the text one character at a time.
pub fn type_text(text: &str, per_char: Duration) {
    let mut buf = [0u16; 2];
    for c in text.chars() {
        let units = c.encode_utf16(&mut buf);
        post_key(0, Some(units));
        std::thread::sleep(per_char);
    }
    buf.iter_mut().for_each(|b| *b = 0);
}

pub fn press_tab() {
    post_key(KEY_TAB, None);
}

pub fn press_return() {
    post_key(KEY_RETURN, None);
}

/// ANSI key code of a letter or digit (US layout positions).
pub fn keycode_for(key: char) -> Option<CGKeyCode> {
    let k = key.to_ascii_lowercase();
    let table: &[(char, CGKeyCode)] = &[
        ('a', 0),
        ('s', 1),
        ('d', 2),
        ('f', 3),
        ('h', 4),
        ('g', 5),
        ('z', 6),
        ('x', 7),
        ('c', 8),
        ('v', 9),
        ('b', 11),
        ('q', 12),
        ('w', 13),
        ('e', 14),
        ('r', 15),
        ('y', 16),
        ('t', 17),
        ('1', 18),
        ('2', 19),
        ('3', 20),
        ('4', 21),
        ('6', 22),
        ('5', 23),
        ('9', 25),
        ('7', 26),
        ('8', 28),
        ('0', 29),
        ('o', 31),
        ('u', 32),
        ('i', 34),
        ('p', 35),
        ('l', 37),
        ('j', 38),
        ('k', 40),
        ('n', 45),
        ('m', 46),
    ];
    table.iter().find(|(c, _)| *c == k).map(|(_, code)| *code)
}

/// Presses a key with modifiers, as a person pressing a shortcut would
/// (used by `wardenfill hotkey-check` to press the fill hotkey).
pub fn press_shortcut(key: char, cmd: bool, ctrl: bool, alt: bool, shift: bool) -> bool {
    let Some(code) = keycode_for(key) else {
        return false;
    };
    let Some(src) = CGEventSource::new(CGEventSourceStateID::HIDSystemState).ok() else {
        return false;
    };
    let mut flags = CGEventFlags::CGEventFlagNull;
    if cmd {
        flags |= CGEventFlags::CGEventFlagCommand;
    }
    if ctrl {
        flags |= CGEventFlags::CGEventFlagControl;
    }
    if alt {
        flags |= CGEventFlags::CGEventFlagAlternate;
    }
    if shift {
        flags |= CGEventFlags::CGEventFlagShift;
    }
    for down in [true, false] {
        let Ok(ev) = CGEvent::new_keyboard_event(src.clone(), code, down) else {
            return false;
        };
        ev.set_flags(flags);
        ev.post(CGEventTapLocation::HID);
    }
    true
}

fn press_code(code: CGKeyCode) -> bool {
    let Some(src) = CGEventSource::new(CGEventSourceStateID::HIDSystemState).ok() else {
        return false;
    };
    for down in [true, false] {
        let Ok(ev) = CGEvent::new_keyboard_event(src.clone(), code, down) else {
            return false;
        };
        ev.set_flags(CGEventFlags::CGEventFlagNull);
        ev.post(CGEventTapLocation::HID);
    }
    true
}

/// Presses one picker key as a real key event, the way a person would
/// (the Mac checks drive the picker panel with this). Clicks aren't keys
/// and return false.
pub fn press_picker_key(key: &wardenfill_core::picker_model::Key) -> bool {
    use wardenfill_core::picker_model::Key;
    match key {
        Key::Up => press_code(126),
        Key::Down => press_code(125),
        Key::Return => press_code(36),
        Key::Escape => press_code(53),
        Key::Backspace => press_code(51),
        Key::Char(c) => {
            type_text(&c.to_string(), Duration::from_millis(5));
            true
        }
        Key::CopyUsername => press_shortcut('1', true, false, false, false),
        Key::CopyPassword => press_shortcut('2', true, false, false, false),
        Key::FillCode => press_shortcut('3', true, false, false, false),
        Key::Click(_) => false,
    }
}

/// A left click at a screen point (top-left origin).
pub fn click_at(x: f64, y: f64) -> bool {
    use core_graphics::event::{CGEventType, CGMouseButton};
    use core_graphics::geometry::CGPoint;
    let Some(src) = CGEventSource::new(CGEventSourceStateID::HIDSystemState).ok() else {
        return false;
    };
    let at = CGPoint::new(x, y);
    for kind in [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp] {
        let Ok(ev) = CGEvent::new_mouse_event(src.clone(), kind, at, CGMouseButton::Left) else {
            return false;
        };
        ev.post(CGEventTapLocation::HID);
        std::thread::sleep(Duration::from_millis(40));
    }
    true
}
