//! A short list put in order by hand: each row by its grip, by the arrow keys, or by VoiceOver's
//! "Move up" and "Move down". The Fantasy leagues, and the Leagues in Settings.

use rune::{El, Tx, col, el, row, text};

use super::{Frame, TOUCH};
use crate::app::State;
use crate::ui::signal::*;

const ROW: f32 = 60.0;

/// The one carried by its grip: which, from where, and how far it has gone in points.
#[derive(Clone)]
pub struct Moving {
    id: String,
    from: usize,
    dy: f32,
}

impl Moving {
    /// Where it would land among `n`.
    fn to(&self, n: usize) -> usize {
        (self.from as f32 + (self.dy / ROW).round()).clamp(0.0, n.saturating_sub(1) as f32) as usize
    }
}

pub type Flip = Box<dyn Fn(&mut State)>;

pub struct Item {
    pub id: String,
    pub name: String,
    pub mark: El,
    /// Shown; else faded, with Show for its key.
    pub on: bool,
    /// None: it can't be hidden.
    pub flip: Option<Flip>,
}

/// `at` is where the one being carried is kept; `put` moves one from here to there.
pub fn list(
    key: &'static str,
    name: &str,
    items: Vec<Item>,
    moving: Option<&Moving>,
    at: fn(&mut State) -> &mut Option<Moving>,
    put: fn(&mut State, usize, usize),
    f: Frame,
) -> El {
    let (k, n) = (f.k, items.len());
    let moving = moving.filter(|m| items.get(m.from).is_some_and(|i| i.id == m.id));
    // As it would be, let go now; the one carried is under the finger, not in its place yet.
    let mut order: Vec<usize> = (0..n).collect();
    if let Some(m) = moving {
        let i = order.remove(m.from);
        order.insert(m.to(n), i);
    }
    let mut rows: Vec<Option<El>> = items.into_iter().enumerate().map(|(i, item)| Some(one(item, i, n, at, put, f))).collect();
    let mut list = panel(k).key(key).role("list").label(name.to_string());
    for (place, i) in order.into_iter().enumerate() {
        let row = super::player::ruled(rows[i].take().expect("each is drawn once"), place + 1 == n, k);
        list = list.child(match moving.filter(|m| m.from == i) {
            Some(m) => row
                .raise()
                .fill(k.surface)
                .radius(14.0)
                .shadow(6.0, 18.0, rune::Color::BLACK.alpha(0.22))
                .offset(0.0, m.dy - (place as f32 - i as f32) * ROW)
                .offset_motion(rune::Anim::INSTANT),
            None => row,
        });
    }
    list
}

fn one(item: Item, i: usize, n: usize, at: fn(&mut State) -> &mut Option<Moving>, put: fn(&mut State, usize, usize), f: Frame) -> El {
    let k = f.k;
    let Item { id, name, mark, on, flip } = item;
    let mut dots = col().gap(4.0);
    for _ in 0..3 {
        let dot = || el().size(3.5, 3.5).radius(1.75).fill(k.muted);
        dots = dots.child(row().gap(4.0).child(dot()).child(dot()));
    }
    let (held, zoom) = (id.clone(), f.zoom);
    let mut grip = row()
        .key(format!("grip-{id}"))
        .role("button")
        .label(format!("Move {name}"))
        .focusable(true)
        .size(TOUCH, TOUCH)
        .center()
        .child(dots)
        .touch_drags_at_once()
        .on_drag(move |s: &mut State, d: &mut rune::Drag, tx: &mut Tx| {
            if d.phase == rune::Phase::Up {
                let Some(m) = at(s).take() else { return };
                if !d.cancelled() {
                    put(s, m.from, m.to(n));
                }
                return;
            }
            let m = Moving { id: held.clone(), from: i, dy: d.dy / zoom };
            let to = m.to(n);
            let was = at(s).replace(m).map_or(i, |m| m.to(n));
            if to != was {
                tx.haptic(rune::Haptic::Selection);
            }
        })
        .on_key(move |s: &mut State, e: &rune::KeyEvent, _| match e.key {
            rune::Key::Up if i > 0 => {
                put(s, i, i - 1);
                true
            }
            rune::Key::Down if i + 1 < n => {
                put(s, i, i + 1);
                true
            }
            _ => false,
        });
    if i > 0 {
        grip = grip.a11y_action("up", "Move up", move |s: &mut State, _| put(s, i, i - 1));
    }
    if i + 1 < n {
        grip = grip.a11y_action("down", "Move down", move |s: &mut State, _| put(s, i, i + 1));
    }
    let word = if on { "Hide" } else { "Show" };
    let toggle = flip.map(|flip| {
        row()
            .key(format!("show-{id}"))
            .role("button")
            .label(format!("{word} {name}"))
            .focusable(true)
            .h(TOUCH)
            .center_y()
            .child(
                key_cap(row().h(36.0).px(12.0).center().radius(10.0), false, k)
                    .child(text(word.to_uppercase()).font(LABEL_3XS_BOLD).color(if on { k.fg } else { k.muted })),
            )
            .on_press(move |s: &mut State, tx: &mut Tx| {
                flip(s);
                tx.haptic(rune::Haptic::Selection);
            })
    });
    let faded = if on { 1.0 } else { 0.5 };
    row()
        .key(format!("edit-{id}"))
        .w_full()
        .min_w(0.0)
        .h(ROW)
        .pl(2.0)
        .pr(10.0)
        .gap(8.0)
        .center_y()
        .child(grip)
        .child(mark.opacity(faded))
        .child(text(name).font(TEXT_SM_SEMI).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0).opacity(faded))
        .children(toggle)
}
