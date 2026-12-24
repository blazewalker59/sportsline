//! `ASWebAuthenticationSession`: the system's sign-in sheet, over the app, so the app stays in
//! front and its loopback listener keeps running. The sheet is closed by the app when the
//! listener has its answer; closed by the Viewer, the sign-in is cancelled.

#![allow(unsafe_code)]

use std::cell::RefCell;

use block2::RcBlock;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, class, define_class, msg_send};
use objc2_foundation::{NSError, NSString, NSURL};

use crate::app::Auth;

#[link(name = "AuthenticationServices", kind = "framework")]
unsafe extern "C" {}

/// The scheme the sheet would hand back. Today's server only answers on loopback, so nothing
/// arrives on it yet (docs/design/iphone.md, option B).
const SCHEME: &str = "sportsline";

define_class!(
    /// Says which window the sheet goes over.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SportslineAuthAnchor"]
    struct Anchor;

    impl Anchor {
        #[unsafe(method_id(presentationAnchorForWebAuthenticationSession:))]
        fn anchor(&self, _session: &AnyObject) -> Option<Retained<AnyObject>> {
            window()
        }
    }
);

impl Anchor {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        unsafe { msg_send![Self::alloc(mtm), init] }
    }
}

/// The app's window: the first scene's first.
fn window() -> Option<Retained<AnyObject>> {
    unsafe {
        let app: Option<Retained<AnyObject>> = msg_send![class!(UIApplication), sharedApplication];
        let scenes: Retained<AnyObject> = msg_send![&*app?, connectedScenes];
        let scene: Option<Retained<AnyObject>> = msg_send![&*scenes, anyObject];
        let windows: Retained<AnyObject> = msg_send![&*scene?, windows];
        msg_send![&*windows, firstObject]
    }
}

thread_local! {
    /// The sheet up now, and its anchor (which it holds only weakly).
    static OPEN: RefCell<Option<(Retained<AnyObject>, Retained<Anchor>)>> = const { RefCell::new(None) };
}

/// Show the sheet on `url`.
pub fn open(url: &str) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    close();
    let done = RcBlock::new(|_url: *mut NSURL, _error: *mut NSError| {
        // Closed by the Viewer. (Closed by `close`, the app is no longer waiting.)
        crate::backend::on_ui(|s, _| {
            if s.auth == Auth::Waiting {
                s.signed_out(None);
            }
        });
    });
    let anchor = Anchor::new(mtm);
    let session: Option<Retained<AnyObject>> = unsafe {
        let url: Option<Retained<NSURL>> = msg_send![class!(NSURL), URLWithString: &*NSString::from_str(url)];
        let url = url.ok_or("the sign-in address isn't a URL")?;
        let raw: Allocated<AnyObject> = msg_send![class!(ASWebAuthenticationSession), alloc];
        msg_send![raw, initWithURL: &*url, callbackURLScheme: &*NSString::from_str(SCHEME), completionHandler: &*done]
    };
    let session = session.ok_or("no sign-in sheet")?;
    let started: Bool = unsafe {
        let _: () = msg_send![&*session, setPresentationContextProvider: &*anchor];
        msg_send![&*session, start]
    };
    if !started.as_bool() {
        return Err("the sign-in sheet didn't open".into());
    }
    OPEN.with(|o| *o.borrow_mut() = Some((session, anchor)));
    Ok(())
}

/// Close the sheet, if it's up.
pub fn close() {
    if let Some((session, _anchor)) = OPEN.with(|o| o.borrow_mut().take()) {
        let _: () = unsafe { msg_send![&*session, cancel] };
    }
}
