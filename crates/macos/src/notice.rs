//! Notifications sent as wardenfill itself, so they carry its name and icon
//! and a click on one opens nothing else. macOS allows this only for an app
//! bundle; the bare binary uses AppleScript, whose notifications belong to
//! Script Editor.

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AnyThread};
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and the class has no
    // instance variables and no Drop.
    #[unsafe(super(NSObject))]
    #[name = "WardenfillNoticeDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        // Without this, macOS hides the banner while wardenfill is the
        // active app, as it is right after the picker.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((
                UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,
            ));
        }
    }
);

/// Whether this process is an app that can send its own notifications. Asking
/// macOS for the notification center without a bundle ends the process.
pub fn available() -> bool {
    let bundle = NSBundle::mainBundle();
    bundle.bundleIdentifier().is_some() && bundle.bundlePath().to_string().ends_with(".app")
}

/// Call once at start: sets the delegate and lets macOS ask the user for
/// permission, so the first notice isn't lost.
pub fn install() {
    if !available() {
        return;
    }
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
    UNUserNotificationCenter::currentNotificationCenter()
        .setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The center doesn't keep its delegate alive; it lives as long as the app.
    std::mem::forget(delegate);
    with_permission(|| {});
}

/// Shows `message`. A new notice replaces the one before it.
pub fn show(message: &str) {
    let message = message.to_string();
    with_permission(move || {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str("wardenfill"));
        content.setBody(&NSString::from_str(&message));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str("wardenfill"),
            &content,
            None,
        );
        let done = RcBlock::new(|e: *mut NSError| {
            if let Some(e) = unsafe { e.as_ref() } {
                log::warn!("notification failed: {}", e.localizedDescription());
            }
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .addNotificationRequest_withCompletionHandler(&request, Some(&done));
    });
}

/// Runs `then` if the user allows notifications. macOS asks only once and
/// answers at once from then on.
fn with_permission(then: impl Fn() + 'static) {
    let answer = RcBlock::new(move |granted: Bool, e: *mut NSError| {
        if granted.as_bool() {
            then();
        } else if let Some(e) = unsafe { e.as_ref() } {
            log::warn!("notifications are off: {}", e.localizedDescription());
        } else {
            log::warn!("notifications are off for wardenfill");
        }
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &answer);
}
