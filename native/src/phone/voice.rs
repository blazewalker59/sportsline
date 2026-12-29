//! Things VoiceOver says by itself: what became of a tap, when it's known later or shows elsewhere.
//! Rune tells iOS nothing of a `status` that changes.

/// Say it, if VoiceOver is on.
pub fn say(what: &str) {
    #[cfg(target_os = "ios")]
    {
        use objc2_foundation::NSString;
        #[link(name = "UIKit", kind = "framework")]
        unsafe extern "C" {
            static UIAccessibilityAnnouncementNotification: u32;
            fn UIAccessibilityPostNotification(what: u32, with: *const NSString);
        }
        let t = NSString::from_str(what);
        // SAFETY: UIKit's own constant and function, on the main thread as every update is; `t` outlives the call.
        unsafe { UIAccessibilityPostNotification(UIAccessibilityAnnouncementNotification, &*t) };
    }
    #[cfg(not(target_os = "ios"))]
    SAID.with_borrow_mut(|s| s.push(what.to_string()));
}

#[cfg(not(target_os = "ios"))]
thread_local!(static SAID: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(vec![]) });

/// What was said since this was last asked: for tests.
#[cfg(not(target_os = "ios"))]
pub fn said() -> Vec<String> {
    SAID.take()
}
