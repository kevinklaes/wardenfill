//! Runs on a Mac with a login session (CI macOS runner, or locally):
//! a copied secret carries the concealed marker and is cleared on time
//! (FILL-040 and TOTP-002 on the real pasteboard).

#[cfg(target_os = "macos")]
#[test]
#[ignore = "touches the real clipboard; run with --include-ignored"]
fn concealed_copy_is_marked_and_cleared() {
    use std::time::Duration;
    use wardenfill_macos::pasteboard;

    pasteboard::set_concealed("wfsecret-pasteboard-test", Duration::from_secs(2));
    assert_eq!(
        pasteboard::current_text().as_deref(),
        Some("wfsecret-pasteboard-test")
    );
    assert!(pasteboard::is_concealed());
    assert!(pasteboard::wait_for_pending_clears());
    assert_ne!(
        pasteboard::current_text().as_deref(),
        Some("wfsecret-pasteboard-test")
    );
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "touches the real clipboard; run with --include-ignored"]
fn clearing_skipped_when_clipboard_changed() {
    use std::time::Duration;
    use wardenfill_macos::pasteboard;

    pasteboard::set_concealed("wfsecret-first", Duration::from_secs(2));
    // The user copies something else.
    pasteboard::set_plain("something the user copied");
    assert!(pasteboard::wait_for_pending_clears());
    assert_eq!(
        pasteboard::current_text().as_deref(),
        Some("something the user copied")
    );
}
