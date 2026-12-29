//! `ASWebAuthenticationSession`: the system's sign-in sheet, over the app. It closes itself on the
//! address it's told to wait for, and hands that to the app; closed by the Viewer, the sign-in is
//! cancelled.

#![allow(unsafe_code)]

use std::cell::RefCell;

use block2::RcBlock;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, class, define_class, msg_send};
use objc2_foundation::{NSError, NSString, NSURL};

use super::connect::{Closed, LINK_HOST, LINK_PATH, SCHEME, Way, closed};

#[link(name = "AuthenticationServices", kind = "framework")]
unsafe extern "C" {}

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

/// Show the sheet on `url`, back by `way`. `done` is told how it closed, unless `close` did it first.
pub fn open(url: &str, way: Way, done: impl Fn(Closed) + 'static) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    close();
    let done = RcBlock::new(move |url: *mut NSURL, error: *mut NSError| {
        // Both are null or good for this call.
        let (url, error) = unsafe { (url.as_ref(), error.as_ref()) };
        done(match (url.and_then(|u| u.absoluteString()), error) {
            (Some(u), _) => Closed::Url(u.to_string()),
            (None, Some(e)) => {
                // The reason has been seen where Apple puts reasons; in case it moves, look for it anywhere.
                let anywhere = || Some(format!("{:?}", e.userInfo())).filter(|i| i.contains("ssociated"));
                closed(e.code(), e.localizedFailureReason().map(|r| r.to_string()).or_else(anywhere))
            }
            (None, None) => Closed::Failed("no answer".into()),
        });
    });
    let anchor = Anchor::new(mtm);
    let session: Option<Retained<AnyObject>> = unsafe {
        let url: Option<Retained<NSURL>> = msg_send![class!(NSURL), URLWithString: &*NSString::from_str(url)];
        let url = url.ok_or("the sign-in address isn't a URL")?;
        let callback = class!(ASWebAuthenticationSessionCallback);
        let callback: Retained<AnyObject> = match way {
            Way::Link => {
                msg_send![callback, callbackWithHTTPSHost: &*NSString::from_str(LINK_HOST), path: &*NSString::from_str(LINK_PATH)]
            }
            Way::Scheme => msg_send![callback, callbackWithCustomScheme: &*NSString::from_str(SCHEME)],
        };
        let raw: Allocated<AnyObject> = msg_send![class!(ASWebAuthenticationSession), alloc];
        msg_send![raw, initWithURL: &*url, callback: &*callback, completionHandler: &*done]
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
