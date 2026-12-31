//! Cash out on the iPhone (docs/design/iphone-cash-out.md): the quote and the hold are the Mac's
//! (`cashout.rs`); from the hold on it's a [`Sale`], which outlives the app. Built only with the
//! `cash-out` feature, which every iPhone build has (ios/build-rust.sh).

// There's a handful of sales at most: their size doesn't matter.
#![allow(clippy::large_enum_variant)]

pub mod net;
pub mod sale;
mod view;

use std::time::{Duration, Instant};

use chrono::Utc;
use rune::{Haptic, HapticOutcome, Tx};

use self::net::{Answer, Ask};
use self::sale::{Book, Found, MINUTE, Over, SECOND, SENDING_FOR, Sale, now};
use super::kalshi::find;
use super::nav::Page;
use crate::api::actions::CashOut;
use crate::app::act::{HOLD, Notice};
use crate::app::extras::CountMode;
use crate::app::{Auth, Load, State};
use crate::backend::{Act, Request};
use crate::cashout::{self, Effect, Phase};
use crate::log;
pub use view::{key, rows, sheet};

/// Where a sale stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Sending,
    /// No answer that says: its record is being read.
    Checking,
    Over(Over),
}

/// The way out of a sale that never settles.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Unlock {
    #[default]
    No,
    /// Reading its record once more, then what Kalshi shows.
    Reading,
    /// What Kalshi showed, and when.
    Shown(f64, i64),
    Cant(String),
}

pub struct Held {
    pub sale: Sale,
    pub stage: Stage,
    pub unlock: Unlock,
    reads: usize,
    last: Option<i64>,
    /// Something was asked about it then, and hasn't been answered.
    asked: Option<i64>,
}

/// An answer that hasn't come by now isn't coming.
const ANSWER_WITHIN: i64 = MINUTE;

impl Held {
    pub fn new(sale: Sale, stage: Stage) -> Held {
        Held { sale, stage, unlock: Unlock::No, reads: 0, last: None, asked: None }
    }

    /// It may still have sold, and the Viewer hasn't said they've looked.
    pub fn locks(&self) -> bool {
        !matches!(self.stage, Stage::Over(_)) && self.sale.unlocked_at.is_none()
    }
}

/// What the finger is holding for.
#[derive(Clone, Debug, PartialEq)]
enum Holding {
    /// A price: quote, dollars, contracts. Another one needs another hold.
    Sell(String, f64, f64),
    Unlock(String),
}

#[derive(Default)]
pub struct Sales {
    /// The signed-in Viewer's id.
    pub viewer: Option<String>,
    pub book: Book,
    /// The real one, while the demo is up: the demo never writes to it.
    aside: Option<Book>,
    pub list: Vec<Held>,
    /// The sale whose sheet is up, by its cash out id.
    pub open: Option<String>,
    /// What for, since when, and when that was last seen to.
    hold: Option<(Holding, Instant, Instant)>,
    /// VoiceOver pressed the key: it asks once more instead of a hold.
    pub asking: bool,
    /// The app isn't in front.
    away: bool,
    /// Read what's held again after a sale, and how often it's been tried.
    resync: Option<(i64, u32)>,
}

const DEMO: &str = "demo";

impl Sales {
    /// Whose sales these are now.
    pub fn signed_in(&mut self, viewer: &str) {
        if self.viewer.as_deref() == Some(viewer) {
            return;
        }
        if viewer == DEMO {
            self.aside = Some(std::mem::replace(&mut self.book, Book::Demo));
        } else {
            self.end_demo();
        }
        self.viewer = Some(viewer.into());
    }

    fn end_demo(&mut self) {
        if let Some(book) = self.aside.take() {
            self.book = book;
        }
        self.list.retain(|h| h.sale.viewer != DEMO);
    }

    /// Theirs.
    pub fn mine(&self) -> impl Iterator<Item = &Held> {
        self.list.iter().filter(|h| Some(&h.sale.viewer) == self.viewer.as_ref())
    }

    /// The sale that keeps this Prediction from being sold again.
    pub fn lock(&self, prediction_id: &str) -> Option<&Held> {
        self.mine().find(|h| h.sale.prediction_id == prediction_id && h.locks())
    }

    pub fn get(&self, id: &str) -> Option<&Held> {
        self.list.iter().find(|h| h.sale.cash_out_id == id)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut Held> {
        self.list.iter_mut().find(|h| h.sale.cash_out_id == id)
    }

    fn save(&self) -> std::io::Result<()> {
        self.book.write(&self.list.iter().map(|h| h.sale.clone()).collect::<Vec<_>>())
    }

    /// How far the hold has got, 0 to 1.
    fn progress(&self, unlocking: bool) -> f32 {
        self.hold
            .as_ref()
            .filter(|(h, ..)| matches!(h, Holding::Unlock(_)) == unlocking)
            .map_or(0.0, |(_, t, _)| (t.elapsed().as_secs_f32() / HOLD.as_secs_f32()).min(1.0))
    }
}

/// Stops the app dead at a step of a sale (`SPORTSLINE_STOP_AT`), to see what it makes of it when
/// it's opened again. Development builds only.
fn stop_at(step: &str) {
    if cfg!(debug_assertions) && std::env::var("SPORTSLINE_STOP_AT").is_ok_and(|s| s == step) {
        // SAFETY: sends this process a signal; nothing of ours runs after it.
        unsafe { libc::raise(libc::SIGKILL) };
    }
}

// ---------------------------------------------------------------- Opening, and what was left

/// The sales this phone was in the middle of when the app last stopped.
pub fn load(s: &mut State, book: Book) {
    let kept = book.read().unwrap_or_else(|e| {
        log::warn("cash-out", format!("the kept sales can't be read: {e}"));
        book.set_aside();
        s.notice =
            Some(Notice { text: "Couldn’t read a sale kept on this iPhone. Check Kalshi before you cash out.".into(), scope: None });
        vec![]
    });
    s.phone.sales.book = book;
    s.phone.sales.list = kept.into_iter().map(|sale| Held::new(sale, Stage::Checking)).collect();
}

/// A Prediction's Cash out: a price, or the sale already under way.
pub fn open(s: &mut State, id: &str) {
    if let Some(h) = s.phone.sales.lock(id) {
        s.phone.sales.open = Some(h.sale.cash_out_id.clone());
        return;
    }
    let Some(combo) = find(s, id).map(|p| p.kind == "combo") else { return };
    s.phone.sales.open = None;
    (s.phone.sales.hold, s.phone.sales.asking) = (None, false);
    s.open_cash_out(id, combo);
}

/// Whichever sheet is up goes. An outcome that's been seen goes with it.
pub fn close(s: &mut State) {
    (s.phone.sales.hold, s.phone.sales.asking) = (None, false);
    s.close_cash_out();
    if let Some(id) = s.phone.sales.open.take() {
        seen(s, &id);
    }
}

/// Put away an outcome the Viewer has read.
pub fn seen(s: &mut State, id: &str) {
    let sales = &mut s.phone.sales;
    if !sales.get(id).is_some_and(|h| matches!(h.stage, Stage::Over(_))) {
        return;
    }
    sales.list.retain(|h| h.sale.cash_out_id != id);
    if let Err(e) = sales.save() {
        log::warn("cash-out", format!("couldn't put away {id}: {e}"));
    }
}

/// Their account is gone, and so is what was kept for it.
pub fn forget(s: &mut State, viewer: &str) {
    s.phone.sales.list.retain(|h| h.sale.viewer != viewer);
    if let Err(e) = s.phone.sales.save() {
        log::warn("cash-out", format!("couldn't forget the kept sales: {e}"));
    }
}

/// Signed out. What's unsettled stays written down under its Viewer, so signing in again unlocks nothing.
pub fn signed_out(s: &mut State) {
    let sales = &mut s.phone.sales;
    sales.end_demo();
    (sales.viewer, sales.open, sales.hold, sales.asking, sales.resync) = (None, None, None, false, None);
    // Its record is read as soon as they're back.
    for h in &mut sales.list {
        (h.last, h.asked, h.unlock) = (None, None, Unlock::No);
    }
}

/// Behind another app, or in front again: no hold carries over, any price is asked for again, and
/// every sale's record is read now.
pub fn on_visibility(s: &mut State, visible: bool) {
    let sales = &mut s.phone.sales;
    (sales.hold, sales.asking) = (None, false);
    if !visible {
        sales.away = true;
        return;
    }
    if !std::mem::take(&mut sales.away) {
        return;
    }
    for h in &mut sales.list {
        h.last = None;
        // What Kalshi showed before then isn't what it shows now.
        if matches!(h.unlock, Unlock::Shown(..)) {
            h.unlock = Unlock::No;
        }
    }
    if s.cash.as_ref().is_some_and(|c| matches!(c.flow.phase, Phase::Quoting | Phase::Single { .. } | Phase::Asking { .. })) {
        s.requote();
    }
}

// ---------------------------------------------------------------- The hold

/// The price on screen, if it can be sold at now.
fn on_offer(s: &State) -> Option<Holding> {
    if s.phone.sales.away || s.sell_blocked().is_some() {
        return None;
    }
    match &s.cash.as_ref()?.flow.phase {
        Phase::Single { quote, count, .. } => Some(Holding::Sell(quote.quote_id.clone(), quote.price, *count)),
        Phase::Asking { quote: Some(q), count, .. } => Some(Holding::Sell(q.id.clone(), q.price, *count)),
        _ => None,
    }
}

/// A sale that can be unlocked now: old enough, with Kalshi's position under a minute old.
fn can_unlock(s: &State) -> Option<Holding> {
    let h = s.phone.sales.get(s.phone.sales.open.as_ref()?)?;
    let fresh = matches!(h.unlock, Unlock::Shown(_, at) if (0..sale::POSITION_GOOD_FOR).contains(&(now() - at)));
    (!s.phone.sales.away && h.locks() && h.sale.can_unlock(now()) && fresh).then(|| Holding::Unlock(h.sale.cash_out_id.clone()))
}

/// The key went down.
pub fn press(s: &mut State, tx: &mut Tx) {
    let what = if s.phone.sales.open.is_some() { can_unlock(s) } else { on_offer(s) };
    if what.is_some() {
        tx.haptic(Haptic::Impact(rune::ImpactStrength::Light));
        tx.wake_after(Duration::from_millis(16));
    }
    s.phone.sales.hold = what.map(|w| (w, Instant::now(), Instant::now()));
}

/// Let go, or off the key: nothing happens.
pub fn release(s: &mut State) {
    s.phone.sales.hold = None;
}

/// VoiceOver's press can't be held: the first asks, and its own key says yes.
pub fn ask_once_more(s: &mut State) {
    s.phone.sales.asking = if s.phone.sales.open.is_some() { can_unlock(s) } else { on_offer(s) }.is_some();
}

/// "Yes" to that.
pub fn confirm_asked(s: &mut State, tx: &mut Tx) {
    if std::mem::take(&mut s.phone.sales.asking) {
        let what = if s.phone.sales.open.is_some() { can_unlock(s) } else { on_offer(s) };
        if let Some(w) = what {
            held(s, w, tx);
        }
    }
}

/// Held for long enough. A check before it (Face ID, say) would go here.
fn held(s: &mut State, what: Holding, tx: &mut Tx) {
    s.phone.sales.hold = None;
    match what {
        Holding::Sell(..) => sell(s, tx),
        Holding::Unlock(id) => unlock(s, &id, tx),
    }
}

/// Write the sale down, then send it. If it can't be written down it isn't sent.
fn sell(s: &mut State, tx: &mut Tx) {
    stop_at("held");
    let Some(viewer) = s.phone.sales.viewer.clone() else { return };
    let Some(sheet) = &mut s.cash else { return };
    let Some((_, _, price, count)) = sheet.flow.offer() else { return };
    let id = sheet.flow.prediction_id.clone();
    let Some((title, side, contracts, combo)) = find_in(&s.preds, &id) else { return };
    if s.phone.sales.lock(&id).is_some() {
        s.cash = None;
        return open(s, &id);
    }
    let sheet = s.cash.as_mut().expect("just looked");
    let Some(Effect::Sell { key, cash_out_id, quote_id, min_proceeds, .. }) = sheet.flow.confirm(Utc::now()).into_iter().next() else {
        return; // the price ran out as it was held
    };
    let sale = Sale {
        viewer,
        prediction_id: id,
        title,
        side,
        combo,
        cash_out_id: cash_out_id.clone(),
        key,
        quote_id,
        count,
        held: contracts,
        price,
        min_proceeds,
        sent_at: now(),
        unlocked_at: None,
        told: false,
    };
    s.phone.sales.list.push(Held::new(sale.clone(), Stage::Sending));
    if let Err(e) = s.phone.sales.save() {
        log::warn("cash-out", format!("not sent, couldn't keep it: {e}"));
        s.phone.sales.list.pop();
        sheet_problem(s, "This iPhone couldn’t save the sale, so it wasn’t sent. Nothing was sold.");
        tx.haptic(Haptic::Notify(HapticOutcome::Error));
        return;
    }
    stop_at("saved");
    tx.haptic(Haptic::Impact(rune::ImpactStrength::Medium));
    // From here it's the sale's sheet. (The quote went with the hold: there's nothing to cancel.)
    s.cash = None;
    s.phone.sales.open = Some(cash_out_id);
    ask(s, Ask::Send(sale));
}

fn sheet_problem(s: &mut State, why: &str) {
    if let Some(sheet) = &mut s.cash {
        sheet.flow.phase = Phase::Problem(why.into());
    }
}

fn find_in(
    preds: &Load<(crate::api::accounts::Predictions, crate::api::accounts::PredictionRecord)>,
    id: &str,
) -> Option<(String, String, f64, bool)> {
    let p = preds.ready()?.0.predictions.iter().find(|p| p.id == id && p.status == "open")?;
    Some((p.title.clone(), p.side.clone(), p.contracts, p.kind == "combo"))
}

fn ask(s: &mut State, a: Ask) {
    s.request(Request::Act(Act::Sale(a)));
}

// ---------------------------------------------------------------- Answers

/// An answer about a sale. Whether anything on screen changed.
pub fn apply(s: &mut State, a: Answer) -> bool {
    match a {
        Answer::Sent { id, result, lost } => {
            stop_at("answered");
            let over = sale::sent(result, lost);
            let Some(h) = s.phone.sales.get_mut(&id) else { return false };
            if h.stage != Stage::Sending {
                return false; // given up on; its record is being read
            }
            match over {
                Some(o) => finish(s, &id, o),
                None => {
                    h.stage = Stage::Checking;
                    (h.reads, h.last) = (0, Some(now()));
                }
            }
        }
        Answer::Read { id, found } => {
            let Some(h) = s.phone.sales.get_mut(&id) else { return false };
            (h.asked, h.last) = (None, Some(now()));
            h.reads += 1;
            if h.stage != Stage::Checking {
                return false;
            }
            if let Found::Unread(why) = &found {
                log::info("cash-out", format!("{id} not read: {why}"));
            }
            match sale::settle(&h.sale, &found, now()) {
                Some(o) => finish(s, &id, o),
                None if h.unlock == Unlock::Reading => {
                    h.asked = Some(now());
                    ask(s, Ask::Position(Some(id)));
                }
                None => {}
            }
        }
        Answer::Position { id, just_read, result } => {
            let shown = match (&id, &result) {
                (Some(id), Ok(p)) => s.phone.sales.get(id).map(|h| sale::position(&h.sale, p, just_read, now())),
                (_, Err(e)) => Some(Err(e.clone())),
                _ => None,
            };
            let landed = result.is_ok() && just_read;
            if let Ok(p) = result {
                let record = crate::api::accounts::PredictionRecord { linked: true, record: vec![] };
                let mut p = *p;
                super::legs::in_order(&mut p.predictions);
                s.preds = Load::Ready((p, record));
            }
            match id {
                Some(id) => {
                    if let (Some(h), Some(shown)) = (s.phone.sales.get_mut(&id), shown)
                        && h.unlock == Unlock::Reading
                    {
                        h.asked = None;
                        h.unlock = shown.map_or_else(Unlock::Cant, |n| Unlock::Shown(n, now()));
                    }
                }
                // After a sale: what was sold is still listed until Kalshi has been read again.
                None if !landed => {
                    if let Some((at, tries)) = &mut s.phone.sales.resync {
                        (*at, *tries) = (now() + 20 * SECOND, *tries + 1);
                    }
                }
                None => {
                    s.phone.sales.resync = None;
                    // Sold in full at a profit, it has an image to share.
                    if let super::nav::Page::Prediction(id) = s.phone.nav.top().clone() {
                        s.read_life(&id, true);
                    }
                }
            }
        }
    }
    true
}

fn finish(s: &mut State, id: &str, over: Over) {
    let up = s.phone.sales.open.as_deref() == Some(id);
    let Some(h) = s.phone.sales.get_mut(id) else { return };
    let unlocked = h.sale.unlocked_at.is_some();
    let sold = matches!(&over, Over::Record(c) if matches!(c.status.as_str(), "filled" | "partial"));
    let (head, line) = words(&over);
    let say = !up && !h.sale.told;
    if say {
        h.sale.told = true;
        let which = if unlocked { "The sale you unlocked: " } else { "" };
        s.notice = Some(Notice { text: format!("{which}{head}. {}. {line}", h.sale.title.trim_end_matches(['?', '.'])), scope: None });
    }
    h.stage = Stage::Over(over);
    h.unlock = Unlock::No;
    if say && let Err(e) = s.phone.sales.save() {
        log::warn("cash-out", format!("{id} will be said again: {e}"));
    }
    if sold {
        s.phone.sales.resync = Some((now(), 0));
    }
}

/// How it came out, in a head and a line.
pub fn words(over: &Over) -> (&'static str, String) {
    match over {
        Over::Record(c) if c.status == "failed" && c.error.as_deref().is_some_and(|e| e.starts_with("Kalshi 4")) => {
            // The server keeps Kalshi's reply as it came; the Viewer gets what it means.
            ("Couldn’t sell", "Kalshi refused it. Nothing was sold.".into())
        }
        Over::Record(c) => cashout::outcome_words(c),
        Over::Nothing(why) | Over::Moved(why) => ("Not sold", why.clone()),
        Over::NoSwitch => ("Not sold", "Cash out is off for this iPhone. Nothing was sold.".into()),
    }
}

// ---------------------------------------------------------------- Unlocking

/// "Check and unlock": its record once more, then what Kalshi shows.
pub fn check_and_unlock(s: &mut State) {
    let Some(id) = s.phone.sales.open.clone() else { return };
    let Some(h) = s.phone.sales.get_mut(&id) else { return };
    if !h.locks() || !h.sale.can_unlock(now()) || h.unlock == Unlock::Reading {
        return;
    }
    h.unlock = Unlock::Reading;
    h.asked = Some(now());
    ask(s, Ask::Read(id));
}

/// They've looked on Kalshi. Sends nothing: Cash out starts over, with what Kalshi shows now.
fn unlock(s: &mut State, id: &str, tx: &mut Tx) {
    let Some(h) = s.phone.sales.get_mut(id) else { return };
    h.sale.unlocked_at = Some(now());
    let (prediction, none) = (h.sale.prediction_id.clone(), matches!(h.unlock, Unlock::Shown(n, _) if n <= 0.0));
    h.unlock = Unlock::No;
    if let Err(e) = s.phone.sales.save() {
        log::warn("cash-out", format!("still locked, couldn't keep it: {e}"));
        if let Some(h) = s.phone.sales.get_mut(id) {
            h.sale.unlocked_at = None;
            h.unlock = Unlock::Cant("This iPhone couldn’t save that, so it’s still locked.".into());
        }
        return;
    }
    tx.haptic(Haptic::Notify(HapticOutcome::Success));
    s.phone.sales.open = None;
    if none || find_in(&s.preds, &prediction).is_none() {
        s.notice = Some(Notice { text: "Kalshi shows none of these left, so there’s nothing to cash out.".into(), scope: None });
    } else {
        open(s, &prediction);
    }
}

// ---------------------------------------------------------------- The clock

/// Whether a sale of this Prediction is on screen.
fn on_screen(s: &State, h: &Held) -> bool {
    s.phone.sales.open.as_ref() == Some(&h.sale.cash_out_id)
        || match s.phone.nav.top() {
            Page::Prediction(id) => *id == h.sale.prediction_id,
            Page::Predictions => true,
            _ => false,
        }
}

pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    if !matches!(s.auth, Auth::SignedIn { .. } | Auth::Demo) || s.phone.sales.away {
        return false;
    }
    let mut changed = hold_on(s, tx);
    // The demo reads no `/viewer`.
    if s.is_demo() {
        s.phone.sales.signed_in(DEMO);
    }
    if s.phone.sales.viewer.is_none() {
        return changed;
    }
    let t = now();
    let mut due = vec![];
    let screens: Vec<bool> = s.phone.sales.list.iter().map(|h| on_screen(s, h)).collect();
    let mine = s.phone.sales.viewer.clone();
    for (h, seen) in s.phone.sales.list.iter_mut().zip(screens) {
        if Some(&h.sale.viewer) != mine.as_ref() {
            continue;
        }
        if h.stage == Stage::Sending {
            let left = SENDING_FOR - h.sale.age(t);
            if left <= 0 {
                (h.stage, h.last) = (Stage::Checking, None);
                changed = true;
            } else {
                tx.wake_after(Duration::from_millis(left as u64));
            }
        }
        if h.stage != Stage::Checking {
            continue;
        }
        // The words change at 5 and 15 minutes, and count down to the second of them.
        if seen && h.sale.unlocked_at.is_none() {
            changed = true;
            tx.wake_after(Duration::from_secs(1));
        }
        if let Some(at) = h.asked {
            if (0..ANSWER_WITHIN).contains(&(t - at)) {
                continue;
            }
            h.asked = None;
            if h.unlock == Unlock::Reading {
                h.unlock = Unlock::Cant("No answer from Sportsline.".into());
            }
        }
        match h.sale.next_read(h.reads, h.last, seen, t) {
            Some(at) if at <= t => {
                h.asked = Some(t);
                due.push(h.sale.cash_out_id.clone());
            }
            Some(at) => tx.wake_after(Duration::from_millis((at - t) as u64)),
            None => {}
        }
    }
    for id in due {
        ask(s, Ask::Read(id));
    }
    // Read for a day since it was unlocked: enough.
    if s.phone.sales.list.iter().any(|h| h.sale.forgotten(t)) {
        s.phone.sales.list.retain(|h| !h.sale.forgotten(t));
        let _ = s.phone.sales.save();
    }
    match s.phone.sales.resync {
        Some((_, tries)) if tries > 4 => s.phone.sales.resync = None,
        Some((at, tries)) if at <= t => {
            // Not again until it answers, or a minute on.
            s.phone.sales.resync = Some((t + MINUTE, tries));
            ask(s, Ask::Position(None));
        }
        Some((at, _)) => tx.wake_after(Duration::from_millis((at - t) as u64)),
        None => {}
    }
    changed
}

/// A gap this long between frames, and the finger may have left without the app hearing of it yet:
/// the hold starts over.
const STALLED: Duration = Duration::from_millis(500);

/// The hold's part: it stops if the price it was for goes, and does its work when it's long enough.
fn hold_on(s: &mut State, tx: &mut Tx) -> bool {
    let now_offered = if s.phone.sales.open.is_some() { can_unlock(s) } else { on_offer(s) };
    if s.phone.sales.asking && now_offered.is_none() {
        s.phone.sales.asking = false;
    }
    let Some((what, mut since, seen)) = s.phone.sales.hold.clone() else { return false };
    if seen.elapsed() >= STALLED {
        since = Instant::now();
    }
    if now_offered.as_ref() != Some(&what) {
        s.phone.sales.hold = None;
        tx.haptic(Haptic::Notify(HapticOutcome::Warning));
    } else if since.elapsed() >= HOLD {
        held(s, what, tx);
    } else {
        s.phone.sales.hold = Some((what, since, Instant::now()));
        tx.wake_after(Duration::from_millis(16));
    }
    true
}

/// How many to sell. Another count stops a hold.
fn pick_count(s: &mut State, mode: CountMode) {
    (s.phone.sales.hold, s.phone.sales.asking) = (None, false);
    s.cash_count_mode(mode);
}

/// The demo's answers: it sells nothing.
pub fn demo(a: Ask) -> Answer {
    match a {
        Ask::Send(sale) => {
            let c = CashOut {
                id: sale.cash_out_id.clone(),
                status: "filled".into(),
                kind: if sale.combo { "combo" } else { "single" }.into(),
                side: sale.side,
                count: sale.count,
                filled_count: Some(sale.count),
                avg_price_dollars: Some(sale.price),
                fees_dollars: Some((7.0 * sale.count * sale.price * (1.0 - sale.price)).ceil() / 100.0),
                quote: None,
                error: None,
            };
            Answer::Sent { id: sale.cash_out_id, result: Ok(c), lost: false }
        }
        Ask::Read(id) => Answer::Read { id, found: Found::Unread("the demo".into()) },
        Ask::Position(id) => Answer::Position { id, just_read: false, result: Err("The demo reads no Kalshi.".into()) },
    }
}
