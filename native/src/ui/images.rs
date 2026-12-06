//! Logos, headshots and League marks in the views (`media`): the image once it's decoded, else
//! what the app drew before it had images (the team's colour, initials, the League's colour) in
//! the very same box, so nothing moves when an image lands or fails. A drawn image has the test
//! id `IMAGE`, a fallback in its place `FALLBACK` (headless tests and tooling count them).

use rune::{Color, El, SurfaceFit, el, text};

use super::format::{league_color, team_color};
use super::theme::Sig;
use crate::api::{League, TeamRef};
use crate::media;

/// The test id of a drawn logo, headshot or mark.
pub const IMAGE: &str = "image";
/// The test id of the fallback drawn in an image's place.
pub const FALLBACK: &str = "image-fallback";

/// `pixels` filling a `size` square (fit inside it).
pub fn fitted(p: &rune::Pixels, size: f32) -> El {
    plain(p, size).test_id(IMAGE)
}

/// `fitted` inside a frame that carries the test id itself.
fn plain(p: &rune::Pixels, size: f32) -> El {
    el().size(size, size).pixels_fit(p, SurfaceFit::Fit)
}

/// A Team's logo in a `size` square; until it's ready (or if it has none) a rounded chip of the
/// team's colour in the middle of the square.
pub fn team_logo(team: &TeamRef, size: f32) -> El {
    logo_box(media::team_logo(team, size), team_color(team), size).label(team.abbreviation.clone())
}

/// A Team's logo in a `size` square once it's ready, else `fallback` (which should be the same
/// size).
pub fn team_logo_or(team: &TeamRef, size: f32, fallback: El) -> El {
    match media::team_logo(team, size) {
        Some(p) => fitted(&p, size).role("img").label(team.abbreviation.clone()),
        None => fallback.test_id(FALLBACK),
    }
}

/// A logo URL (a Team the API gives no `TeamRef` for, a Follow) in a `size` square, else a chip
/// of `fallback`.
pub fn logo_url(url: Option<&str>, fallback: Color, size: f32) -> El {
    logo_box(media::logo(url, size), fallback, size)
}

/// `team_logo` on a background that's dark (or light) whatever the theme.
pub fn team_logo_on(team: &TeamRef, size: f32, dark_surface: bool) -> El {
    logo_box(media::logo_on(team.logo_url.as_deref(), size, dark_surface), team_color(team), size).label(team.abbreviation.clone())
}

fn logo_box(pixels: Option<rune::Pixels>, fallback: Color, size: f32) -> El {
    match pixels {
        Some(p) => fitted(&p, size).role("img"),
        None => {
            let chip = (size * 0.64).round();
            el().size(size, size).center().child(el().size(chip, chip).radius(chip * 0.28).fill(fallback)).role("img").test_id(FALLBACK)
        }
    }
}

/// A League's mark in a `size` square, else a dot of the League's colour.
pub fn league_logo(league: League, size: f32) -> El {
    let e = match media::league_logo(league, size) {
        Some(p) => fitted(&p, size),
        None => {
            let dot = (size * 0.5).round();
            el().size(size, size).center().child(el().size(dot, dot).radius(dot / 2.0).fill(league_color(league))).test_id(FALLBACK)
        }
    };
    e.role("img").label(league.label())
}

/// The Timeline's avatar for a Play (the web's TeamAvatar): the acting Team's logo on the
/// surface in a circle, else its abbreviation on its colour (the League's for a Game-wide Play).
pub fn team_avatar(team: Option<&TeamRef>, league: League, size: f32, k: Sig) -> El {
    let circle = el().size(size, size).center().radius(size / 2.0);
    let logo = team.and_then(|t| media::team_logo(t, size - 8.0));
    match (team, logo) {
        (Some(_), Some(p)) => circle.fill(k.surface).border(1.0, k.border).child(plain(&p, size - 8.0)).test_id(IMAGE),
        (None, _) => match media::league_logo(league, size - 10.0) {
            Some(p) => circle.fill(k.surface).border(1.0, k.border).child(plain(&p, size - 10.0)).test_id(IMAGE),
            None => circle.fill(league_color(league)).child(initials_text(league.label(), size)).test_id(FALLBACK),
        },
        (Some(t), None) => circle.fill(team_color(t)).child(initials_text(&t.abbreviation, size)).test_id(FALLBACK),
    }
}

fn initials_text(s: &str, size: f32) -> El {
    text(s.to_string()).font(rune::tok::TextStyle::new((size * 0.31).round(), 800.0)).color(Color::WHITE)
}

/// A Player in a circle (the web's PlayerAvatar): their headshot, else initials on their Team's
/// colour; with their Team's logo as a badge on the corner once it's ready.
pub fn player_avatar(name: &str, headshot: Option<&str>, team: Option<&TeamRef>, size: f32, k: Sig) -> El {
    let circle = el().size(size, size).radius(size / 2.0).border(1.0, k.border);
    let face = match media::headshot(headshot, size) {
        Some(p) => circle.fill(k.surface).pixels_fit(&p, SurfaceFit::Fill).test_id(IMAGE),
        None => {
            let initials: String = name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect();
            // White on the Team's colour; muted ink on the well when the Team isn't known.
            let (fill, ink) = team.map_or((k.well, k.muted), |t| (team_color(t), Color::WHITE));
            circle
                .fill(fill)
                .center()
                .child(text(initials).font(rune::tok::TextStyle::new(size * 0.36, 800.0)).color(ink))
                .test_id(FALLBACK)
        }
    };
    let mut out = el().size(size, size).child(face);
    let badge = (size * 0.42).round();
    if size >= 28.0
        && let Some(p) = team.and_then(|t| media::team_logo(t, badge - 4.0))
    {
        out = out.child(
            el().absolute(size - badge + 2.0, size - badge + 2.0)
                .size(badge, badge)
                .radius(badge / 2.0)
                .fill(k.surface)
                .border(1.0, k.border)
                .center()
                .child(fitted(&p, badge - 4.0)),
        );
    }
    out.role("img").label(name.to_string())
}

/// A Follow's mark (the web's FollowsScreen): a Player's headshot, a Team's logo, a League's
/// mark, `size` square.
pub fn follow_mark(f: &crate::api::MeFollow, size: f32, k: Sig) -> El {
    match &f.follow {
        crate::api::ViewerFollow::Player { .. } => player_avatar(&f.label, f.headshot_url.as_deref(), None, size, k),
        crate::api::ViewerFollow::Team { .. } => logo_url(f.logo_url.as_deref(), league_color(f.league), size).label(f.label.clone()),
        crate::api::ViewerFollow::League { league } => league_logo(*league, size),
    }
}
