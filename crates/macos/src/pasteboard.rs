//! Clipboard with the concealed marker and timed clearing (FILL-040,
//! TOTP-001/002). The `org.nspasteboard.ConcealedType` and `TransientType`
//! markers tell clipboard managers not to show or keep the value.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::{NSData, NSString};

const CONCEALED: &str = "org.nspasteboard.ConcealedType";
const TRANSIENT: &str = "org.nspasteboard.TransientType";

static PENDING_CLEARS: AtomicUsize = AtomicUsize::new(0);

/// Puts `text` on the general pasteboard, marked concealed, and clears it
/// after `clear_after` unless something else was copied in the meantime.
pub fn set_concealed(text: &str, clear_after: Duration) {
    let change = unsafe {
        let pb = NSPasteboard::generalPasteboard();
        pb.clearContents();
        let s = NSString::from_str(text);
        pb.setString_forType(&s, NSPasteboardTypeString);
        let empty = NSData::new();
        pb.setData_forType(Some(&empty), &NSString::from_str(CONCEALED));
        pb.setData_forType(Some(&empty), &NSString::from_str(TRANSIENT));
        pb.changeCount()
    };
    PENDING_CLEARS.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || {
        std::thread::sleep(clear_after);
        let pb = NSPasteboard::generalPasteboard();
        if pb.changeCount() == change {
            pb.clearContents();
        }
        PENDING_CLEARS.fetch_sub(1, Ordering::SeqCst);
    });
}

/// Waits until every scheduled clearing has run. A short-lived process
/// (`wardenfill fill`) calls this before exiting so a copied secret doesn't
/// stay on the clipboard.
pub fn wait_for_pending_clears() -> bool {
    let had = PENDING_CLEARS.load(Ordering::SeqCst) > 0;
    while PENDING_CLEARS.load(Ordering::SeqCst) > 0 {
        std::thread::sleep(Duration::from_millis(200));
    }
    had
}

/// Puts plain text on the pasteboard, as another app would (tests).
pub fn set_plain(text: &str) {
    let pb = NSPasteboard::generalPasteboard();
    pb.clearContents();
    pb.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
}

/// Current pasteboard text (for the Tier B check of clearing).
pub fn current_text() -> Option<String> {
    let pb = NSPasteboard::generalPasteboard();
    pb.stringForType(unsafe { NSPasteboardTypeString })
        .map(|s| s.to_string())
}

/// Whether the current pasteboard item carries the concealed marker.
pub fn is_concealed() -> bool {
    let pb = NSPasteboard::generalPasteboard();
    pb.dataForType(&NSString::from_str(CONCEALED)).is_some()
}
