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
pub static CHEVRON_DOWN: Icon = line!("phone-chevron-down", r#"<path stroke-width="2.5" d="M6 9l6 6 6-6"/>"#);
pub static CHEVRON_UP: Icon = line!("phone-chevron-up", r#"<path stroke-width="2.5" d="M6 15l6-6 6 6"/>"#);
pub static SPARK: Icon = Icon {
    name: "phone-spark",
    view: 24.0,
    body: r#"<path fill="currentColor" d="M12 2l2.4 6.6L21 11l-6.6 2.4L12 20l-2.4-6.6L3 11l6.6-2.4z"/>"#,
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
