//! The web's section icons (layout/NavIcon.tsx): a 1.75 line on a 24 grid, in ink.

use rune::Icon;

macro_rules! line {
    ($name:literal, $body:literal) => {
        Icon {
            name: $name,
            view: 24.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</g>"
            ),
        }
    };
}

pub static ALL: Icon = line!(
    "phone-all",
    r#"<rect x="4" y="4" width="7" height="7" rx="1.5"/><rect x="13" y="4" width="7" height="7" rx="1.5"/><rect x="4" y="13" width="7" height="7" rx="1.5"/><rect x="13" y="13" width="7" height="7" rx="1.5"/>"#
);
pub static FOLLOWS: Icon = line!("phone-follows", r#"<path d="m12 3 2.8 5.7 6.2.9-4.5 4.4 1 6.2L12 17.3 6.5 20.2l1-6.2L3 9.6l6.2-.9z"/>"#);
pub static PREDICTIONS: Icon = line!("phone-predictions", r#"<path d="M3 17l6-6 4 4 8-8M15 7h6v6"/>"#);
pub static FANTASY: Icon =
    line!("phone-fantasy", r#"<path d="M8 21h8M12 17v4M7 4h10v5a5 5 0 0 1-10 0zM7 6H4v2a3 3 0 0 0 3 3M17 6h3v2a3 3 0 0 1-3 3"/>"#);
pub static REACTIONS: Icon =
    line!("phone-reactions", r#"<circle cx="12" cy="12" r="9"/><path d="M8.5 14.5a4.5 4.5 0 0 0 7 0M9 9.5h.01M15 9.5h.01"/>"#);
pub static SHARE: Icon = line!("phone-share", r#"<path stroke-width="2.2" d="M12 15V3.5M8 7l4-3.5L16 7M7 11H5v9.5h14V11h-2"/>"#);
pub static CHEVRON_DOWN: Icon = line!("phone-chevron-down", r#"<path stroke-width="2.5" d="M6 9l6 6 6-6"/>"#);
pub static CHEVRON_UP: Icon = line!("phone-chevron-up", r#"<path stroke-width="2.5" d="M6 15l6-6 6 6"/>"#);
pub static SETTINGS: Icon =
    line!("phone-settings", r#"<path d="M4 7h9M19 7h1M4 17h1M11 17h9"/><circle cx="16" cy="7" r="2.6"/><circle cx="8" cy="17" r="2.6"/>"#);
pub static CHECK: Icon = line!("phone-check", r#"<path stroke-width="3" d="M5 12.5l4.5 4.5L19 7"/>"#);
pub static MINUS: Icon = line!("phone-minus", r#"<path stroke-width="3" d="M5 12h14"/>"#);
pub static CROSS: Icon = line!("phone-cross", r#"<path stroke-width="3" d="M6 6l12 12M18 6L6 18"/>"#);
pub static PERSON: Icon = line!(
    "phone-person",
    r#"<circle cx="12" cy="8" r="4" stroke-width="2.2"/><path stroke-width="2.2" d="M5 20c0-3.9 3.1-6 7-6s7 2.1 7 6"/>"#
);
#[cfg(feature = "lineup")]
pub static LOCK: Icon = line!("phone-lock", r#"<path stroke-width="2.2" d="M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3"/>"#);
#[cfg(feature = "lineup")]
pub static SWAP: Icon = line!("phone-swap", r#"<path stroke-width="2.4" d="M8 20V5M4 9l4-4 4 4M16 4v15M12 15l4 4 4-4"/>"#);
pub static SEARCH: Icon =
    line!("phone-search", r#"<circle cx="11" cy="11" r="6.5" stroke-width="2.2"/><path stroke-width="2.2" d="M16 16l4.5 4.5"/>"#);
pub static PLUS: Icon = line!("phone-plus", r#"<path stroke-width="3" d="M12 5v14M5 12h14"/>"#);
/// A claim: it waits for waivers.
pub static CLOCK: Icon =
    line!("phone-clock", r#"<circle cx="12" cy="12" r="9" stroke-width="2.2"/><path stroke-width="2.2" d="M12 7v5.5l3.5 2"/>"#);
pub static CHEVRON_LEFT: Icon = line!("phone-chevron-left", r#"<path stroke-width="2.5" d="M15 6l-6 6 6 6"/>"#);
pub static CHEVRON_RIGHT: Icon = line!("phone-chevron-right", r#"<path stroke-width="2.5" d="M9 6l6 6-6 6"/>"#);
pub static SPARK: Icon = Icon {
    name: "phone-spark",
    view: 24.0,
    body: r#"<path fill="currentColor" d="M12 2l2.4 6.6L21 11l-6.6 2.4L12 20l-2.4-6.6L3 11l6.6-2.4z"/>"#,
};

/// Apple's mark, for "Continue with Apple" (developer.apple.com/design/human-interface-guidelines/sign-in-with-apple).
pub static APPLE: Icon = Icon {
    name: "phone-apple",
    view: 24.0,
    body: r##"<path fill="currentColor" d="M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039-.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39-2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052-2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701"/>"##,
};

/// Google's mark, in its own colors (developers.google.com/identity/branding-guidelines).
pub static GOOGLE: Icon = Icon {
    name: "phone-google",
    view: 48.0,
    body: concat!(
        r##"<path fill="#EA4335" d="M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z"/>"##,
        r##"<path fill="#4285F4" d="M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z"/>"##,
        r##"<path fill="#FBBC05" d="M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z"/>"##,
        r##"<path fill="#34A853" d="M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z"/>"##
    ),
};

/// A Scope's icon: a League's is All's.
pub fn scope(scope: &str) -> &'static Icon {
    match scope {
        "following" => &FOLLOWS,
        "predictions" => &PREDICTIONS,
        "fantasy" => &FANTASY,
        _ => &ALL,
    }
}
