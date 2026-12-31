//! Share on a Prediction that made money, won or cashed out (predictions/ShareWin.tsx): its image first, as a post or a story, with the amounts or
//! without, then the system's share sheet. The server says what goes where; ios/Bridge/Poster.swift draws it, so it's
//! only ever on this phone, and what's previewed is the file that's shared.

use rune::tok::TextStyle;
use rune::{El, Pixels, Tx, col, el, icon, row, text};

use super::kalshi::choice;
use super::{Frame, alerts, icons, nav};
use crate::api::accounts::Prediction;
use crate::api::record::{Poster, Posters};
use crate::app::{Load, State};
use crate::ui::signal::*;
use crate::ui::theme::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Post,
    Story,
}

/// Which of a Prediction's images: never one with amounts on it once they've been turned off.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Which {
    prediction: String,
    shape: Shape,
    hidden: bool,
}

struct Drawn {
    of: Which,
    /// None: it couldn't be.
    image: Option<(Pixels, Vec<u8>)>,
}

#[derive(Default)]
pub struct Look {
    /// The Prediction whose sheet is up.
    pub open: Option<String>,
    shape: Shape,
    hidden: bool,
    /// The last one asked for; an answer to an earlier one is dropped.
    asked: Option<(u64, Which)>,
    drawn: Option<Drawn>,
}

impl Look {
    fn which(&self) -> Option<Which> {
        Some(Which { prediction: self.open.clone()?, shape: self.shape, hidden: self.hidden })
    }
}

fn posters<'a>(s: &'a State, id: &str) -> Option<&'a Posters> {
    match s.more.odds.get(id) {
        Some(Load::Ready(d)) => d.share.as_ref(),
        _ => None,
    }
}

fn poster<'a>(p: &'a Posters, w: &Which) -> &'a Poster {
    match (w.shape, w.hidden) {
        (Shape::Post, false) => &p.post,
        (Shape::Post, true) => &p.hidden_post,
        (Shape::Story, false) => &p.story,
        (Shape::Story, true) => &p.hidden_story,
    }
}

/// The Share key, for one with an image to share. What was read before it was bought into again isn't it.
pub fn key(s: &State, p: &Prediction, k: Sig) -> Option<El> {
    if p.status == "open" || p.pnl.is_none_or(|d| d <= 0.0) {
        return None;
    }
    posters(s, &p.id)?;
    let id = p.id.clone();
    Some(share_key("share-win", k).on_press(move |s: &mut State, _: &mut Tx| open(s, &id)))
}

/// Its sheet, with the amounts as they were left last time.
pub fn open(s: &mut State, id: &str) {
    let hidden = crate::prefs::load().share_hidden;
    s.phone.share = Look { open: Some(id.to_string()), hidden, ..Look::default() };
    draw(s);
}

/// Its sheet, with the amounts off (`-hidden`) or as a story (`-story`), whatever was chosen last.
#[cfg(debug_assertions)]
pub fn open_as(s: &mut State, id: &str, which: &str) {
    open(s, id);
    (s.phone.share.hidden, s.phone.share.shape) =
        (which.contains("hidden"), if which.contains("story") { Shape::Story } else { Shape::Post });
    draw(s);
}

/// The demo's combo, sold.
#[cfg(debug_assertions)]
pub fn scene(s: &mut State, how: &str) {
    let all: std::collections::HashMap<String, Posters> =
        serde_json::from_str(include_str!("../demo/posters-sold.json")).expect("the demo's images");
    let part = how == "partly";
    let Load::Ready((p, _)) = &mut s.preds else { return };
    let Some(p) = p.predictions.iter_mut().find(|p| p.id == "pr_3") else { return };
    let (status, result) = if part { ("settled", Some("lost")) } else { ("closed", None) };
    (p.status, p.result) = (status.into(), result.map(Into::into));
    (p.contracts, p.cost, p.sold) = (100.0, 20.0, Some(if part { 60.0 } else { 100.0 }));
    (p.payout, p.pnl) = if part { (Some(33.4), Some(12.6)) } else { (Some(71.5), Some(50.7)) };
    (p.chance, p.entry_chance, p.value) = (None, Some(0.2), None);
    if part {
        p.legs[0].status = "lost".into();
    }
    let at = |i: u32| crate::api::accounts::Point {
        at: format!("2026-12-30T{:02}:{:02}", 20 + i / 60, i % 60),
        chance: 0.2 + 0.5 * f64::from(i) / 120.0 + 0.07 * (f64::from(i) / 9.0).sin(),
    };
    let share = all.get(if part { "partly" } else { "sold" }).cloned();
    let detail =
        crate::api::record::PredictionDetail { history: (0..120).map(at).collect(), entry_chance: Some(0.2), moves: vec![], share };
    s.more.odds.insert("pr_3".into(), Load::Ready(detail));
}

fn share_key(key: &'static str, k: Sig) -> El {
    super::wide_key_with(key, "Share", true, Some(icon(&icons::SHARE, 18.0).color(k.bg)), k)
}

fn close(s: &mut State) {
    s.phone.share = Look::default();
}

/// Has what's chosen drawn, unless it is already or is on its way.
pub fn draw(s: &mut State) {
    let Some(want) = s.phone.share.which() else { return };
    let l = &s.phone.share;
    if l.drawn.as_ref().is_some_and(|d| d.of == want) || l.asked.as_ref().is_some_and(|(_, w)| *w == want) {
        return;
    }
    let Some(p) = posters(s, &want.prediction).map(|p| poster(p, &want).clone()) else { return };
    // With its line, where there is one.
    let p = super::poster::Field::of(s, &want.prediction).and_then(|f| super::poster::with_line(&p, &f)).unwrap_or(p);
    let n = l.asked.as_ref().map_or(1, |(n, _)| n + 1);
    s.phone.share.asked = Some((n, want));
    if let Some(image) = bridge::draw(&p, n) {
        drawn(s, n, Some(image));
    }
}

fn drawn(s: &mut State, n: u64, image: Option<(Pixels, Vec<u8>)>) {
    let l = &mut s.phone.share;
    if let Some((_, of)) = l.asked.take_if(|(at, _)| *at == n) {
        l.drawn = Some(Drawn { of, image });
    }
}

pub fn sheet(s: &State, f: Frame) -> Option<El> {
    let l = &s.phone.share;
    let want = l.which()?;
    let p = poster(posters(s, &want.prediction)?, &want);
    let k = f.k;
    let ready = l.drawn.as_ref().filter(|d| d.of == want);
    // The rest of the sheet, and a little of the screen behind it, always fit.
    let room = (f.height - f.top - f.bottom - 315.0).clamp(110.0, 440.0);
    let (w, h) = (p.width as f32, p.height as f32);
    let scale = ((room - 32.0) / h).min((f.width - 64.0) / w);
    let mut frame = well(row(), k).key("share-preview").w_full().h(room).center().radius(16.0);
    frame = match ready.map(|d| &d.image) {
        Some(Some((pixels, _))) => frame.child(
            el().key("share-image")
                .role("img")
                .label(p.words())
                .size(w * scale, h * scale)
                .radius(8.0)
                .pixels_fit(pixels, rune::SurfaceFit::Fit),
        ),
        Some(None) => frame.child(text("Couldn’t draw it.").font(TEXT_SM).color(k.muted)),
        None => frame,
    };
    let shapes = choice(
        "share-shape",
        "Shape",
        &[(Shape::Post, "Post"), (Shape::Story, "Story")],
        l.shape,
        |s: &mut State, shape| {
            s.phone.share.shape = shape;
            draw(s);
        },
        k,
    );
    let amounts = panel(k).px(16.0).py(4.0).child(
        row().w_full().center_y().child(text("Show amounts").font(TextStyle::new(16.0, 600.0)).color(k.fg).w(0.0).grow(1.0)).child(
            alerts::toggle("share-amounts", "Show amounts", !l.hidden, false, k).on_press(|s: &mut State| {
                let hidden = !s.phone.share.hidden;
                s.phone.share.hidden = hidden;
                crate::prefs::update(|p| p.share_hidden = hidden);
                draw(s);
            }),
        ),
    );
    let can = ready.is_some_and(|d| d.image.is_some());
    let share = share_key("share-send", k).opacity(if can { 1.0 } else { 0.6 }).disabled(!can).on_press(|s: &mut State| {
        let l = &s.phone.share;
        if let Some((d, want)) = l.drawn.as_ref().zip(l.which())
            && d.of == want
            && let Some((_, png)) = &d.image
        {
            bridge::share(png);
        }
    });
    let head = row()
        .w_full()
        .center_y()
        .justify_between()
        .child(text("Share").font(TITLE).color(k.fg).role("heading"))
        .child(nav::small_key("share-close", "Done", k).on_press(close));
    // The key stays put; what's over it scrolls when a small phone or large text needs it.
    let most = (f.height - f.top - f.bottom - 165.0).max(46.0);
    let feed = col().w_full().min_w(0.0).gap(14.0).child(frame).child(shapes).child(amounts);
    let feed = col().key("share-scroll").w_full().max_h(most).min_h(0.0).child(feed).scroll(rune::ScrollSpec::default());
    let body = col().w_full().min_w(0.0).gap(14.0).child(head).child(feed).child(share);
    Some(super::sheet("share-sheet", "Share", f, body, close))
}

#[cfg(target_os = "ios")]
mod bridge {
    use std::sync::Once;

    use rune::Pixels;

    use crate::api::record::Poster;

    type Done = extern "C" fn(u64, *const u8, isize, isize, *const u8, isize);

    unsafe extern "C" {
        fn sportsline_poster_face(data: *const u8, count: isize);
        fn sportsline_poster_draw(json: *const u8, count: isize, n: u64, done: Done);
        fn sportsline_poster_share(png: *const u8, count: isize);
    }

    /// The web's files, in the order Poster.swift reads them.
    static FACES: [&[u8]; 4] = [
        include_bytes!("../../../src/fonts/inter-latin.woff2"),
        include_bytes!("../../../src/fonts/inter-latin-ext.woff2"),
        include_bytes!("../../../src/fonts/space-mono-700-latin.woff2"),
        include_bytes!("../../../src/fonts/doto-latin.woff2"),
    ];

    extern "C" fn done(n: u64, rgba: *const u8, width: isize, height: isize, png: *const u8, count: isize) {
        let image = (!rgba.is_null() && !png.is_null()).then(|| {
            // SAFETY: both are as long as they say and good until this returns.
            let (rgba, png) = unsafe {
                (std::slice::from_raw_parts(rgba, (width * height * 4) as usize), std::slice::from_raw_parts(png, count as usize))
            };
            (Pixels::from_rgba(width as u32, height as u32, rgba.to_vec()), png.to_vec())
        });
        crate::backend::on_ui(move |s, tx| {
            super::drawn(s, n, image);
            tx.animated();
        });
    }

    /// The answer comes to `done`.
    pub fn draw(p: &Poster, n: u64) -> Option<(Pixels, Vec<u8>)> {
        static READY: Once = Once::new();
        // SAFETY (all of these): what's passed is copied before it returns, and `done` lives as long as the app.
        READY.call_once(|| FACES.iter().for_each(|f| unsafe { sportsline_poster_face(f.as_ptr(), f.len() as isize) }));
        let json = serde_json::to_vec(p).unwrap_or_default();
        unsafe { sportsline_poster_draw(json.as_ptr(), json.len() as isize, n, done) }
        None
    }

    pub fn share(png: &[u8]) {
        unsafe { sportsline_poster_share(png.as_ptr(), png.len() as isize) }
    }
}

/// Only an iPhone draws it: a Mac shows its paper, for the screens' own tests.
#[cfg(not(target_os = "ios"))]
mod bridge {
    use rune::Pixels;

    use crate::api::record::Poster;

    pub fn draw(p: &Poster, _: u64) -> Option<(Pixels, Vec<u8>)> {
        Some((Pixels::from_rgba(p.width, p.height, [17, 17, 17, 255].repeat((p.width * p.height) as usize)), vec![]))
    }

    pub fn share(_: &[u8]) {}
}
