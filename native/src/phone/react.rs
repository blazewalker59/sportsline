//! Reactions on a Play (chat/Reactions.tsx): what was given, under its bubble, and the bar a long
//! press on it opens, or the button on the Play's own page.

use rune::tok::TextStyle;
use rune::{El, PointerEvent, Tx, el, icon, row, text};

use super::{Frame, TOUCH};
use crate::api::TimelineItem;
use crate::api::actions::REACTIONS;
use crate::app::State;
use crate::ui::signal::*;
use crate::ui::theme::*;

/// The Play being reacted to, and where the finger was.
pub struct Reacting {
    pub item: String,
    /// None when its own page's button opened it, which it's then beside.
    pub at: Option<[f32; 2]>,
}

/// Its counts, most first, with the Viewer's own as they last left it.
fn tally(s: &State, it: &TimelineItem) -> (Vec<(String, u32)>, Option<String>) {
    let read = it.reactions.clone().unwrap_or_default();
    let mut counts: Vec<(String, u32)> = read.counts.iter().map(|c| (c.emoji.clone(), c.count)).collect();
    if !s.account.reactions.knows(&it.id) {
        return (counts, read.mine);
    }
    let mine = s.my_reaction(&it.id).map(str::to_string);
    if mine != read.mine {
        if let Some(c) = read.mine.as_ref().and_then(|was| counts.iter_mut().find(|c| c.0 == *was)) {
            c.1 = c.1.saturating_sub(1);
        }
        if let Some(now) = &mine {
            match counts.iter_mut().find(|c| c.0 == *now) {
                Some(c) => c.1 += 1,
                None => counts.push((now.clone(), 1)),
            }
        }
        counts.retain(|c| c.1 > 0);
        counts.sort_by_key(|c| std::cmp::Reverse(c.1));
    }
    (counts, mine)
}

pub fn pills(s: &State, it: &TimelineItem, k: Sig) -> Option<El> {
    let (counts, mine) = tally(s, it);
    if counts.is_empty() {
        return None;
    }
    let mut r = row().key(format!("reactions-{}", it.id)).mt(-10.0).px(8.0).gap(4.0);
    for (emoji, n) in counts {
        let own = mine.as_deref() == Some(&emoji);
        let mut p = row()
            .h(22.0)
            .px(6.0)
            .gap(3.0)
            .center_y()
            .radius(10.0)
            .fill(if own { k.fg } else { k.surface })
            .border(1.0, if own { k.fg } else { k.border })
            .label(format!("{emoji} {n}{}", if own { ", yours" } else { "" }))
            .child(text(emoji).font(TextStyle::new(12.0, 400.0)));
        if n > 1 {
            p = p.child(text(n.to_string()).font(LABEL_3XS_BOLD).color(if own { k.bg } else { k.muted }));
        }
        r = r.child(p);
    }
    Some(r)
}

/// Give `emoji`, or take it back when it's the Viewer's already (here, or as the server read it).
fn give(s: &mut State, id: &str, emoji: &str) {
    if !s.account.reactions.knows(id)
        && let Some(it) = super::play::item(s, id).cloned()
    {
        s.note_items(&[it]);
    }
    s.react(id.to_string(), emoji);
}

/// A long press on a bubble opens the bar over it.
pub fn holds(e: El, it: &TimelineItem) -> El {
    let id = it.id.clone();
    e.on_long_press(move |s: &mut State, at: PointerEvent, tx: &mut Tx| {
        tx.haptic(rune::Haptic::Impact(rune::ImpactStrength::Medium));
        s.phone.reacting = Some(Reacting { item: id.clone(), at: Some([at.window_x, at.window_y]) });
    })
}

/// A quiet key by a Play: the Viewer's Reaction to it, or a face to add one.
pub fn button(s: &State, it: &TimelineItem, k: Sig) -> El {
    let mine = tally(s, it).1;
    let id = it.id.clone();
    let said = mine.as_ref().map_or("React".to_string(), |m| format!("Your Reaction: {m}"));
    let face = match mine {
        Some(m) => text(m).font(TextStyle::new(20.0, 400.0)),
        None => icon(&super::icons::REACTIONS, 20.0).color(k.muted),
    };
    key_cap(row().size(TOUCH, TOUCH).radius(12.0).center().shrink_by(0.0), false, k)
        .key("play-react")
        .role("button")
        .label(said)
        .focusable(true)
        .press_scale(0.94)
        .child(face)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            tx.haptic(rune::Haptic::Selection);
            s.phone.reacting = Some(Reacting { item: id.clone(), at: None });
        })
}

/// The six, over where the finger was; a tap anywhere else puts them away.
pub fn bar(s: &State, f: Frame) -> Option<El> {
    let r = s.phone.reacting.as_ref()?;
    let k = f.k;
    let mine = super::play::item(s, &r.item).and_then(|it| tally(s, it).1);
    let across = if f.width >= 6.0 * TOUCH + 5.0 * 6.0 + 18.0 + 16.0 { 6 } else { 3 };
    let width = across as f32 * TOUCH + (across - 1) as f32 * 6.0 + 18.0;
    let height = (6 / across) as f32 * (TOUCH + 6.0) + 14.0;
    let bar = row().key("react-bar");
    let bar = match r.at {
        Some(at) => {
            let [x, y] = at.map(|v| v / f.zoom);
            let left = (x - width / 2.0).clamp(8.0, (f.width - width - 8.0).max(8.0));
            let above = y - height - 28.0;
            bar.absolute(left, if above > f.top + 8.0 { above } else { y + 28.0 })
        }
        None => bar.anchored("play-react", rune::Side::Bottom, rune::Align::End, 8.0),
    };
    let mut keys = bar.w(width).padding(8.0).pb(10.0).gap(6.0).flex_wrap().radius(18.0);
    keys = keys
        .fill(k.surface)
        .border(1.0, k.border)
        .shadow(8.0, 24.0, rune::Color::BLACK.alpha(0.3))
        .role("dialog")
        .label("React")
        .modal(true, |s: &mut State| s.phone.reacting = None);
    for (i, e) in REACTIONS.iter().enumerate() {
        let on = mine.as_deref() == Some(*e);
        let id = r.item.clone();
        let cap = key_cap(el().size(TOUCH, TOUCH).radius(12.0).center(), false, k);
        let cap = if on { cap.fill(k.fg).gradient(k.fg, k.fg) } else { cap };
        keys = keys.child(
            cap.key(format!("react-{i}"))
                .role("button")
                .label(format!("React {e}"))
                .checked(on)
                .focusable(true)
                .press_scale(0.92)
                .child(text(*e).font(TextStyle::new(24.0, 400.0)))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    tx.haptic(rune::Haptic::Selection);
                    s.phone.reacting = None;
                    give(s, &id, REACTIONS[i]);
                }),
        );
    }
    Some(el().key("react-layer").absolute(0.0, 0.0).w_full().h_full().raise().child(keys))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{ItemReactions, ReactionCount};

    #[test]
    fn a_reaction_moves_the_viewers_own_count() {
        let mut s = State::demo(crate::config::Config::from_env());
        let mut it = s.shown()[0].clone();
        it.reactions = Some(ItemReactions {
            counts: vec![ReactionCount { emoji: "🔥".into(), count: 2 }, ReactionCount { emoji: "👏".into(), count: 1 }],
            mine: Some("👏".into()),
        });
        assert_eq!(tally(&s, &it).1.as_deref(), Some("👏"));
        // The server's 👏 is taken back by a tap on it.
        s.tl.items.insert(it.id.clone(), it.clone());
        give(&mut s, &it.id, "👏");
        assert_eq!(s.my_reaction(&it.id), None);
        assert_eq!(tally(&s, &it), (vec![("🔥".to_string(), 2)], None));
        give(&mut s, &it.id, "🔥");
        assert_eq!(tally(&s, &it), (vec![("🔥".to_string(), 3)], Some("🔥".to_string())));
        give(&mut s, &it.id, "🔥");
        assert_eq!(tally(&s, &it), (vec![("🔥".to_string(), 2)], None));
    }
}
