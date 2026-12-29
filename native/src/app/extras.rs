//! Sharp picks, the Record, a Prediction's odds over its life, Alert levels, college opt-ins, the
//! price display and the theme: their state (`State::more`), what they ask the server (`Ask`,
//! carried as `Act::More` so it runs beside the other actions), and the answers (`Answer`,
//! through `State::apply_more`). Cash out's typed count lives here too; the sale itself stays in
//! cashout.rs, whose guards (one key per quote, quote expiry, minProceeds) are untouched.

use std::collections::{HashMap, HashSet};

use chrono::{Local, NaiveDate, Utc};

use super::act::Notice;
use super::{Load, State, Tab};
use crate::api::accounts::Point;
use crate::api::actions::{ActionError, new_key};
use crate::api::alerts::AlertLevels;
use crate::api::last_night::LastNight;
use crate::api::record::{OddsWindow, PredictionDetail, PredictionMove, RangeKey, RecordQuery, RecordSummary, fake, local_zone};
use crate::api::sharp::{PickOutcome, PriceDisplay, Slate};
use crate::api::{self, Client, League, MeFollow};
use crate::log;

/// What Settings shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    Leagues,
    Alerts,
    Display,
    Keyboard,
    Updates,
}

/// The Record's breakdown table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Breakdown {
    #[default]
    Sport,
    Market,
    Size,
    Legs,
}

/// How many contracts the cash-out sheet sells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CountMode {
    #[default]
    All,
    Half,
    /// A typed number (`More::cash_count`): sold only once a quote for exactly that many is shown.
    Custom,
}

pub struct More {
    pub slate: Load<Option<Slate>>,
    pub history: Load<Vec<PickOutcome>>,
    /// Picks opened for their detail.
    pub open_picks: HashSet<String>,
    pub range: RangeKey,
    /// A custom range's first and last day.
    pub custom: (NaiveDate, NaiveDate),
    /// The Record for the query it answers (a newer query's answer replaces it).
    pub record: Option<(RecordQuery, Load<RecordSummary>)>,
    pub breakdown: Breakdown,
    /// Each Prediction's odds since it was made, by id (the last day comes with `/predictions`).
    pub odds: HashMap<String, Load<PredictionDetail>>,
    pub odds_window: OddsWindow,
    /// Predictions are being read again under what's shown, and whether the Viewer asked for it (then a
    /// failure is said).
    #[cfg(feature = "phone")]
    pub rereading: Option<bool>,
    /// Last night, the Sports Day it was read on and when; and the night whose card was put away here.
    pub night: Load<LastNight>,
    pub night_read: Option<(String, std::time::Instant)>,
    pub night_dismissed: Option<String>,
    pub alerts: Load<AlertLevels>,
    pub price_display: PriceDisplay,
    pub settings_tab: SettingsTab,
    /// College Teams to opt in to, and the filter over them.
    pub college: Load<Vec<MeFollow>>,
    pub college_q: rune::TextEdit,
    /// The cash-out sheet's typed count.
    pub cash_count: rune::TextEdit,
    /// Settings → Keyboard → "Show shortcuts on buttons" (off by default; remembered on this
    /// Mac). Read by whatever draws keycap hints.
    pub show_shortcut_hints: bool,
}

impl More {
    pub fn new() -> More {
        let today = Local::now().date_naive();
        More {
            slate: Load::Idle,
            history: Load::Idle,
            open_picks: HashSet::new(),
            range: crate::prefs::load().range,
            custom: (today - chrono::Duration::days(13), today),
            record: None,
            breakdown: Breakdown::default(),
            odds: HashMap::new(),
            odds_window: OddsWindow::Life,
            #[cfg(feature = "phone")]
            rereading: None,
            night: Load::Idle,
            night_read: None,
            night_dismissed: None,
            alerts: Load::Idle,
            price_display: PriceDisplay::default(),
            settings_tab: SettingsTab::default(),
            college: Load::Idle,
            college_q: rune::TextEdit::new(""),
            cash_count: rune::TextEdit::new(""),
            show_shortcut_hints: crate::prefs::load().shortcut_hints,
        }
    }
}

impl Default for More {
    fn default() -> Self {
        More::new()
    }
}

// ---------------------------------------------------------------- Requests and answers

/// What this part of the app asks the server.
#[derive(Clone, Debug)]
pub enum Ask {
    Slate,
    History,
    Record(RecordQuery),
    Odds(String),
    Night,
    DismissNight { key: String, sports_day: String },
    Alerts,
    SetAlerts { key: String, levels: AlertLevels },
    SetPriceDisplay { key: String, display: PriceDisplay },
    CollegeTeams,
}

type R<T> = Result<T, crate::api::Error>;

pub enum Answer {
    Slate(R<Option<Slate>>),
    History(R<Vec<PickOutcome>>),
    Record(RecordQuery, Box<R<RecordSummary>>),
    Odds(String, Box<R<PredictionDetail>>),
    Night(Box<R<LastNight>>),
    NightDismissed(Result<(), ActionError>),
    Alerts(R<AlertLevels>),
    AlertsSaved { sent: AlertLevels, before: AlertLevels, result: Result<AlertLevels, ActionError> },
    PriceDisplaySaved { sent: PriceDisplay, before: PriceDisplay, result: Result<PriceDisplay, ActionError> },
    CollegeTeams(R<Vec<MeFollow>>),
}

const COLLEGE: [League; 2] = [League::Cfb, League::Cbb];

impl Ask {
    /// Against the server (on an action thread).
    pub fn run(self, c: &Client, before: Before) -> Answer {
        match self {
            Ask::Slate => Answer::Slate(c.sharp_slate()),
            Ask::History => Answer::History(c.sharp_history()),
            Ask::Record(q) => {
                let r = c.record_summary(&q);
                Answer::Record(q, Box::new(r))
            }
            Ask::Odds(id) => {
                let r = c.prediction_detail(&id, OddsWindow::Life);
                Answer::Odds(id, Box::new(r))
            }
            Ask::Night => Answer::Night(Box::new(c.last_night())),
            Ask::DismissNight { key, sports_day } => Answer::NightDismissed(c.dismiss_last_night(&key, &sports_day)),
            Ask::Alerts => Answer::Alerts(c.alert_levels()),
            Ask::SetAlerts { key, levels } => {
                Answer::AlertsSaved { sent: levels, before: before.levels, result: c.set_alert_levels(&key, &levels) }
            }
            Ask::SetPriceDisplay { key, display } => {
                Answer::PriceDisplaySaved { sent: display, before: before.display, result: c.set_price_display(&key, display) }
            }
            Ask::CollegeTeams => Answer::CollegeTeams(c.followable_teams(&COLLEGE)),
        }
    }

    /// From the demo data.
    pub fn demo(self, before: Before) -> Answer {
        let today = crate::demo::SPORTS_DAY;
        match self {
            Ask::Slate => Answer::Slate(Ok(Some(api::sharp::demo::slate(today, &(Utc::now() + chrono::Duration::hours(3)).to_rfc3339())))),
            Ask::History => Answer::History(Ok(api::sharp::demo::history(today))),
            Ask::Record(q) => {
                let r = crate::demo::predictions().map(|(_, rec)| fake::summary(&rec.record, q.range, Utc::now(), q.custom, &Local));
                Answer::Record(q, Box::new(r))
            }
            Ask::Odds(id) => {
                let r = crate::demo::predictions().and_then(|(p, _)| {
                    let p = p.predictions.into_iter().find(|p| p.id == id).ok_or(crate::api::Error::Api {
                        status: 404,
                        code: "not_found".into(),
                        message: "No such Prediction".into(),
                    })?;
                    Ok(demo_life(&p))
                });
                Answer::Odds(id, Box::new(r))
            }
            Ask::Night => Answer::Night(Box::new(Ok(demo_night()))),
            Ask::DismissNight { .. } => Answer::NightDismissed(Ok(())),
            Ask::Alerts => Answer::Alerts(Ok(DEMO_ALERTS.lock().map(|g| *g).unwrap_or_default())),
            Ask::SetAlerts { levels, .. } => {
                if let Ok(mut g) = DEMO_ALERTS.lock() {
                    *g = levels;
                }
                Answer::AlertsSaved { sent: levels, before: before.levels, result: Ok(levels) }
            }
            Ask::SetPriceDisplay { display, .. } => {
                Answer::PriceDisplaySaved { sent: display, before: before.display, result: Ok(display) }
            }
            Ask::CollegeTeams => Answer::CollegeTeams(Ok(demo_college())),
        }
    }
}

/// What a write replaces, to put back if it's refused.
#[derive(Clone, Copy, Debug, Default)]
pub struct Before {
    pub levels: AlertLevels,
    pub display: PriceDisplay,
}

/// The demo's night, always this morning's.
fn demo_night() -> LastNight {
    let mut n: LastNight = serde_json::from_str(include_str!("../demo/last-night.json")).expect("the demo's Last night");
    n.card_until = (Utc::now() + chrono::Duration::hours(3)).to_rfc3339();
    n
}

static DEMO_ALERTS: std::sync::Mutex<AlertLevels> = std::sync::Mutex::new(AlertLevels {
    following: api::alerts::FollowingLevel::Scores,
    predictions: api::alerts::PredictionLevel::Key,
    fantasy: api::alerts::FantasyLevel::Key,
});

/// The demo's life of a Prediction: its last day stretched back since it was made, with a
/// slow drift and a few scoring plays, so the chart has a life to show.
fn demo_life(p: &crate::api::accounts::Prediction) -> PredictionDetail {
    let Some(first) = p.history.first().map(|h| h.chance) else {
        let share = (p.result.as_deref() == Some("won")).then(|| serde_json::from_str(include_str!("../demo/posters.json")).ok()).flatten();
        return PredictionDetail { history: vec![], entry_chance: p.entry_chance, moves: vec![], share };
    };
    let now = Utc::now();
    let hours = 30;
    let mut history: Vec<Point> = (0..hours * 4)
        .map(|i| {
            let t = now - chrono::Duration::hours(hours + 24) + chrono::Duration::minutes(i * 15);
            let wave = ((i as f64) * 0.35).sin() * 0.025;
            Point { at: t.to_rfc3339(), chance: (p.entry_chance.unwrap_or(first) + wave + i as f64 * 0.0004).clamp(0.01, 0.99) }
        })
        .collect();
    history.extend(p.history.iter().cloned());
    let at = |h: i64| (now - chrono::Duration::hours(h)).to_rfc3339();
    let moves = vec![
        PredictionMove {
            at: at(20),
            headline: "Three-pointer".into(),
            description: "Brunson pull-up three from the top.".into(),
            team: Some("NYK".into()),
            color: Some("#f58426".into()),
        },
        PredictionMove {
            at: at(9),
            headline: "Dunk".into(),
            description: "Tatum drives baseline and throws it down.".into(),
            team: Some("BOS".into()),
            color: Some("#007a33".into()),
        },
        PredictionMove {
            at: at(2),
            headline: "Three-pointer".into(),
            description: "Hart corner three, Knicks by six.".into(),
            team: Some("NYK".into()),
            color: Some("#f58426".into()),
        },
    ];
    PredictionDetail { history, entry_chance: p.entry_chance, moves, share: None }
}

fn demo_college() -> Vec<MeFollow> {
    let teams = [
        ("tm_cfb_ind", "Indiana Hoosiers", "Big Ten", "cfb"),
        ("tm_cfb_osu", "Ohio State Buckeyes", "Big Ten", "cfb"),
        ("tm_cfb_ore", "Oregon Ducks", "Big Ten", "cfb"),
        ("tm_cfb_uga", "Georgia Bulldogs", "SEC", "cfb"),
        ("tm_cfb_tex", "Texas Longhorns", "SEC", "cfb"),
        ("tm_cbb_duke", "Duke Blue Devils", "ACC", "cbb"),
        ("tm_cbb_uconn", "UConn Huskies", "Big East", "cbb"),
        ("tm_cbb_stj", "St. John's Red Storm", "Big East", "cbb"),
        ("tm_cbb_ku", "Kansas Jayhawks", "Big 12", "cbb"),
    ];
    teams
        .iter()
        .filter_map(|(id, name, conf, league)| {
            serde_json::from_value(serde_json::json!({
                "follow": { "kind": "team", "teamId": id }, "label": name, "detail": conf, "league": league, "logoUrl": null
            }))
            .ok()
        })
        .collect()
}

// ---------------------------------------------------------------- What the Viewer does

impl State {
    fn ask(&mut self, a: Ask) {
        let before = Before { levels: self.more.alerts.ready().copied().unwrap_or_default(), display: self.more.price_display };
        for r in self.backend.request(crate::backend::Request::Act(crate::backend::Act::More(a, before))) {
            self.apply(r);
        }
    }

    /// Sharp picks and their record, and the Record (with the Predictions screen; REFRESH).
    pub fn load_sharp(&mut self) {
        self.more.slate = Load::Loading;
        self.ask(Ask::Slate);
        self.more.history = Load::Loading;
        self.ask(Ask::History);
        self.load_record();
    }

    /// The Record for the range shown (a newer range's answer replaces an older one's).
    pub fn load_record(&mut self) {
        let q = RecordQuery { range: self.more.range, custom: self.more.custom, tz: local_zone() };
        self.more.record = Some((q.clone(), Load::Loading));
        self.ask(Ask::Record(q));
    }

    pub fn toggle_pick(&mut self, id: &str) {
        if !self.more.open_picks.remove(id) {
            self.more.open_picks.insert(id.to_string());
        }
    }

    pub fn set_range(&mut self, key: RangeKey) {
        if self.more.range == key {
            return;
        }
        self.more.range = key;
        crate::prefs::update(|p| p.range = key);
        self.load_record();
    }

    /// Move a custom range's first (`from`) or last day by `days`, keeping first ≤ last ≤ today.
    pub fn shift_custom(&mut self, from: bool, days: i64) {
        let today = Local::now().date_naive();
        let before = self.more.custom;
        let (a, b) = &mut self.more.custom;
        if from {
            *a = (*a + chrono::Duration::days(days)).min(*b);
        } else {
            *b = (*b + chrono::Duration::days(days)).clamp(*a, today);
        }
        if self.more.custom != before && self.more.range == RangeKey::Custom {
            self.load_record();
        }
    }

    /// The pane's odds: since it was made (read once per Prediction), or the last day.
    pub fn set_odds_window(&mut self, w: OddsWindow) {
        self.more.odds_window = w;
        self.load_odds();
    }

    /// The open Prediction's life, if the pane shows it and it isn't read yet.
    pub fn load_odds(&mut self) {
        let Some(id) = self.pred_sel.clone() else { return };
        if self.more.odds_window == OddsWindow::Life && !matches!(self.more.odds.get(&id), Some(Load::Ready(_) | Load::Loading)) {
            self.more.odds.insert(id.clone(), Load::Loading);
            self.ask(Ask::Odds(id));
        }
    }

    /// Read Predictions again, keeping what's shown until the answer (and if there isn't one).
    #[cfg(feature = "phone")]
    pub fn reread_predictions(&mut self, asked: bool) {
        if let Some(was) = &mut self.more.rereading {
            *was |= asked;
            return;
        }
        self.more.rereading = Some(asked);
        self.request(crate::backend::Request::Predictions);
    }

    /// The same for Sharp picks, their record and the Record.
    #[cfg(feature = "phone")]
    pub fn reread_record(&mut self) {
        self.ask(Ask::Slate);
        self.ask(Ask::History);
        if let Some(q) = self.more.record.as_ref().map(|(q, _)| q.clone()) {
            self.ask(Ask::Record(q));
        }
    }

    /// A Prediction's odds since it was made; `again` reads them under what's shown.
    #[cfg(feature = "phone")]
    pub fn read_life(&mut self, id: &str, again: bool) {
        match self.more.odds.get(id) {
            Some(Load::Loading) => return,
            Some(Load::Ready(_)) if again => {}
            Some(Load::Ready(_) | Load::Failed(_)) if !again => return,
            _ => {
                self.more.odds.insert(id.to_string(), Load::Loading);
            }
        }
        self.ask(Ask::Odds(id.to_string()));
    }

    /// Read Last night, unless it has been on this Sports Day and lately.
    pub fn want_night(&mut self) {
        let today = self.view.today.clone();
        let lately = |(day, at): &(String, std::time::Instant)| *day == today && at.elapsed().as_secs() < 300;
        if !self.more.night_read.as_ref().is_some_and(lately) {
            self.read_night();
        }
    }

    pub fn read_night(&mut self) {
        let today = self.view.today.clone();
        // Another day's isn't last night's.
        if self.more.night.ready().is_none() || self.more.night_read.as_ref().is_some_and(|(day, _)| *day != today) {
            self.more.night = Load::Loading;
        }
        self.more.night_read = Some((today, std::time::Instant::now()));
        self.ask(Ask::Night);
    }

    /// The night whose card is up: something happened in it, and it hasn't been put away or run out.
    pub fn night_card(&self) -> Option<&LastNight> {
        let n = self.more.night.ready()?;
        let away = n.dismissed || self.more.night_dismissed.as_ref() == Some(&n.sports_day);
        (n.eventful && !away && n.in_time(Utc::now())).then_some(n)
    }

    /// Gone at once, and on the Viewer's other devices once the server has it.
    pub fn dismiss_night(&mut self) {
        let Some(sports_day) = self.more.night.ready().map(|n| n.sports_day.clone()) else { return };
        self.more.night_dismissed = Some(sports_day.clone());
        self.ask(Ask::DismissNight { key: new_key(), sports_day });
    }

    /// The college Teams to opt in to (once).
    pub fn load_college(&mut self) {
        if matches!(self.more.college, Load::Idle | Load::Failed(_)) {
            self.more.college = Load::Loading;
            self.ask(Ask::CollegeTeams);
        }
    }

    pub fn open_settings_tab(&mut self, tab: SettingsTab) {
        if self.tab != Tab::Settings {
            self.open_settings();
        }
        self.more.settings_tab = tab;
        if tab == SettingsTab::Leagues {
            self.load_college();
        }
        if tab == SettingsTab::Alerts {
            self.load_alerts();
            // Predictions and Fantasy levels show once those are linked.
            if matches!(self.preds, Load::Idle) {
                self.load_predictions();
            }
            if matches!(self.fantasy, Load::Idle) {
                self.load_fantasy();
            }
        }
    }

    /// The account's Alert levels, unless read or on their way: the Alerts screen shows them and
    /// this Mac's notifications follow them (notify.rs, through `alert_on`).
    pub fn load_alerts(&mut self) {
        if matches!(self.more.alerts, Load::Idle | Load::Failed(_)) {
            self.more.alerts = Load::Loading;
            self.ask(Ask::Alerts);
        }
    }

    /// A new Alert level: shown at once, saved behind (the web's useAlertLevels).
    pub fn set_alerts(&mut self, levels: AlertLevels) {
        let Load::Ready(now) = &mut self.more.alerts else { return };
        if *now == levels {
            return;
        }
        let before = *now;
        *now = levels;
        let key = new_key();
        let before_all = Before { levels: before, display: self.more.price_display };
        for r in self.backend.request(crate::backend::Request::Act(crate::backend::Act::More(Ask::SetAlerts { key, levels }, before_all))) {
            self.apply(r);
        }
    }

    pub fn set_price_display(&mut self, d: PriceDisplay) {
        self.edited();
        if self.more.price_display == d {
            return;
        }
        let before = Before { levels: self.more.alerts.ready().copied().unwrap_or_default(), display: self.more.price_display };
        self.more.price_display = d;
        for r in self
            .backend
            .request(crate::backend::Request::Act(crate::backend::Act::More(Ask::SetPriceDisplay { key: new_key(), display: d }, before)))
        {
            self.apply(r);
        }
    }

    /// "Show shortcuts on buttons", remembered on this Mac.
    pub fn set_shortcut_hints(&mut self, on: bool) {
        self.more.show_shortcut_hints = on;
        crate::prefs::update(|p| p.shortcut_hints = on);
    }

    /// Light (`Some(false)`), Graphite (`Some(true)`), or the Mac's (`None`); remembered on this Mac.
    pub fn set_dark(&mut self, dark: Option<bool>) {
        self.dark = dark;
        crate::prefs::update(|p| p.dark = dark);
    }

    // ------------------------------------------------------------ Cash out's count

    /// What the count picker says: All, Half, or a typed number.
    pub fn cash_count_mode(&mut self, mode: CountMode) {
        let Some(sheet) = &mut self.cash else { return };
        sheet.count = mode;
        sheet.hold = None;
        match mode {
            CountMode::All => self.requote_count(None),
            CountMode::Half => {
                let half = self.held().map(|h| (h / 2.0).floor()).filter(|c| *c >= 1.0);
                self.requote_count(half)
            }
            // Nothing sells until the typed number is quoted.
            CountMode::Custom => {
                if self.more.cash_count.text.trim().is_empty() {
                    self.more.cash_count = rune::TextEdit::new(self.held().map(crate::ui::format::num).unwrap_or_default());
                }
            }
        }
    }

    /// Quote the typed count (Return, or GET PRICE). Refused, with why, unless it's one Kalshi takes.
    pub fn quote_typed_count(&mut self) {
        let held = self.held().unwrap_or(0.0);
        match parse_count(&self.more.cash_count.text, held) {
            Ok(n) => self.requote_count(Some(n)),
            Err(why) => self.notice = Some(Notice { text: why.into(), scope: None }),
        }
    }

    fn requote_count(&mut self, count: Option<f64>) {
        let Some(sheet) = &mut self.cash else { return };
        let effects = sheet.flow.requote(count);
        self.run_cash(effects);
    }

    /// Contracts held on the sheet's Prediction.
    pub fn held(&self) -> Option<f64> {
        let id = &self.cash.as_ref()?.flow.prediction_id;
        self.preds.ready()?.0.predictions.iter().find(|p| &p.id == id).map(|p| p.contracts)
    }

    /// Why the confirm key can't sell now, if it can't: a typed count that isn't the one quoted.
    pub fn sell_blocked(&self) -> Option<&'static str> {
        let sheet = self.cash.as_ref()?;
        if sheet.count != CountMode::Custom {
            return None;
        }
        let quoted = sheet.flow.offer().map(|o| o.3);
        match parse_count(&self.more.cash_count.text, self.held().unwrap_or(0.0)) {
            Ok(n) if quoted.is_some_and(|q| (q - n).abs() < 1e-9) => None,
            Ok(_) => Some("Get the price for this count first."),
            Err(why) => Some(why),
        }
    }

    // ------------------------------------------------------------ Answers

    pub(super) fn apply_more(&mut self, a: Answer) -> bool {
        match a {
            Answer::Slate(r) => self.more.slate.settle(r),
            Answer::History(r) => self.more.history.settle(r),
            Answer::Record(q, r) => match &mut self.more.record {
                Some((asked, slot)) if *asked == q => slot.settle(*r),
                _ => return false,
            },
            Answer::Odds(id, r) => {
                let r = *r;
                self.more.odds.entry(id).or_insert(Load::Idle).settle(r);
            }
            Answer::CollegeTeams(r) => self.more.college = Load::from(r),
            Answer::Night(r) => self.more.night.settle(*r),
            // It stays away here; another device may still show it.
            Answer::NightDismissed(Err(e)) => crate::log::warn("night", format!("couldn't put the card away: {e:?}")),
            Answer::NightDismissed(Ok(())) => {}
            Answer::Alerts(r) => self.more.alerts = Load::from(r),
            Answer::AlertsSaved { sent, before, result } => match result {
                Ok(saved) => {
                    // A later change may be on its way; only settle the one this answers.
                    if self.more.alerts.ready() == Some(&sent) {
                        self.more.alerts = Load::Ready(saved);
                    }
                }
                Err(ActionError::Uncertain(_)) => {
                    self.more.alerts = Load::Loading;
                    self.ask(Ask::Alerts);
                }
                Err(e) => {
                    if self.more.alerts.ready() == Some(&sent) {
                        self.more.alerts = Load::Ready(before);
                    }
                    self.action_failed(&e);
                }
            },
            Answer::PriceDisplaySaved { sent, before, result } => match result {
                Ok(d) => {
                    if self.more.price_display == sent {
                        self.more.price_display = d;
                    }
                }
                Err(ActionError::Refused { status: 404, .. }) => {
                    log::info("settings", "price display: no endpoint to save it; kept on this Mac");
                    self.notice =
                        Some(Notice { text: "Couldn’t save this to your account. It’s set on this Mac only.".into(), scope: None });
                }
                Err(ActionError::Uncertain(_)) => {}
                Err(e) => {
                    if self.more.price_display == sent {
                        self.more.price_display = before;
                    }
                    self.action_failed(&e);
                }
            },
        }
        true
    }

    fn action_failed(&mut self, e: &ActionError) {
        log::info("action", format!("{e:?}"));
        if let ActionError::Unauthorized = e {
            self.signed_out(Some(e.user_message()));
            return;
        }
        self.notice = Some(Notice::from_error(e));
    }
}

/// A count Kalshi takes (the web's validCount): positive, in hundredths, no more than held.
pub fn parse_count(text: &str, held: f64) -> Result<f64, &'static str> {
    let n: f64 = text.trim().parse().map_err(|_| "Type how many contracts to sell.")?;
    if !n.is_finite() || n <= 0.0 {
        return Err("Sell at least some contracts.");
    }
    if (n * 100.0 - (n * 100.0).round()).abs() > 1e-6 {
        return Err("Contracts go to the hundredth.");
    }
    if n > held + 1e-9 {
        return Err("More than you hold.");
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cashout::Phase;
    use crate::config::Config;

    fn demo() -> State {
        let mut s = State::demo(Config::from_env());
        s.go(Tab::Predictions);
        s
    }

    #[test]
    fn the_predictions_screen_reads_the_slate_and_its_record() {
        let s = demo();
        assert!(matches!(s.more.slate, Load::Ready(Some(ref sl)) if sl.picks.len() == 6));
        assert!(matches!(s.more.history, Load::Ready(ref h) if h.len() == 180));
    }

    #[test]
    fn a_typed_count_is_quoted_before_it_can_sell() {
        let mut s = demo();
        s.open_cash_out("pr_1", false);
        assert!(matches!(s.cash.as_ref().map(|c| &c.flow.phase), Some(Phase::Single { count, .. }) if *count == 40.0));
        assert_eq!(s.sell_blocked(), None, "all 40, as quoted");
        s.cash_count_mode(CountMode::Custom);
        s.more.cash_count = rune::TextEdit::new("12");
        assert_eq!(s.sell_blocked(), Some("Get the price for this count first."), "the shown price is for 40");
        // A confirm sends nothing.
        s.confirm_cash_out();
        assert!(matches!(s.cash.as_ref().map(|c| &c.flow.phase), Some(Phase::Single { .. })));
        s.quote_typed_count();
        assert!(matches!(s.cash.as_ref().map(|c| &c.flow.phase), Some(Phase::Single { count, .. }) if *count == 12.0));
        assert_eq!(s.cash.as_ref().and_then(|c| c.flow.count), Some(12.0));
        assert_eq!(s.sell_blocked(), None);
        // Typing again blocks it until quoted again.
        s.more.cash_count = rune::TextEdit::new("13");
        assert!(s.sell_blocked().is_some());
        s.more.cash_count = rune::TextEdit::new("12");
        s.confirm_cash_out();
        assert!(matches!(s.cash.as_ref().map(|c| &c.flow.phase), Some(Phase::Done(c)) if c.status == "filled"));
    }

    #[test]
    fn counts_kalshi_wont_take_are_refused_and_nothing_is_asked() {
        assert_eq!(parse_count("41", 40.0), Err("More than you hold."));
        assert_eq!(parse_count("0", 40.0), Err("Sell at least some contracts."));
        assert_eq!(parse_count("1.234", 40.0), Err("Contracts go to the hundredth."));
        assert_eq!(parse_count("abc", 40.0), Err("Type how many contracts to sell."));
        assert_eq!(parse_count(" 12.5 ", 40.0), Ok(12.5));
        let mut s = demo();
        s.open_cash_out("pr_1", false);
        s.cash_count_mode(CountMode::Custom);
        s.more.cash_count = rune::TextEdit::new("400");
        s.quote_typed_count();
        assert_eq!(s.notice.as_ref().map(|n| n.text.as_str()), Some("More than you hold."));
        assert_eq!(s.cash.as_ref().and_then(|c| c.flow.count), None, "still the quote for all");
    }

    #[test]
    fn half_quotes_half_and_all_quotes_everything() {
        let mut s = demo();
        s.open_cash_out("pr_1", false);
        s.cash_count_mode(CountMode::Half);
        assert_eq!(s.cash.as_ref().and_then(|c| c.flow.count), Some(20.0));
        s.cash_count_mode(CountMode::All);
        assert_eq!(s.cash.as_ref().and_then(|c| c.flow.count), None);
    }

    #[test]
    fn alert_levels_change_at_once_and_save() {
        let mut s = demo();
        s.open_settings_tab(SettingsTab::Alerts);
        assert_eq!(s.tab, Tab::Settings);
        let mut l = *s.more.alerts.ready().expect("levels");
        l.following = api::alerts::FollowingLevel::Finals;
        s.set_alerts(l);
        assert_eq!(s.more.alerts.ready().map(|l| l.following), Some(api::alerts::FollowingLevel::Finals));
        // A refusal puts back what was there.
        let before = l;
        let mut next = l;
        next.fantasy = api::alerts::FantasyLevel::Off;
        s.more.alerts = Load::Ready(next);
        s.apply_more(Answer::AlertsSaved {
            sent: next,
            before,
            result: Err(ActionError::Refused { status: 400, code: "bad".into(), message: "No.".into() }),
        });
        assert_eq!(s.more.alerts.ready(), Some(&before));
        assert_eq!(s.notice.as_ref().map(|n| n.text.as_str()), Some("No."));
    }

    #[test]
    fn the_price_display_shows_at_once_and_stays_when_the_server_cant_save_it() {
        let mut s = demo();
        s.set_price_display(PriceDisplay::Multiplier);
        assert_eq!(s.more.price_display, PriceDisplay::Multiplier);
        s.apply_more(Answer::PriceDisplaySaved {
            sent: PriceDisplay::Multiplier,
            before: PriceDisplay::Cents,
            result: Err(ActionError::Refused { status: 404, code: "not_found".into(), message: String::new() }),
        });
        assert_eq!(s.more.price_display, PriceDisplay::Multiplier);
        s.apply_more(Answer::PriceDisplaySaved {
            sent: PriceDisplay::Multiplier,
            before: PriceDisplay::Cents,
            result: Err(ActionError::Refused { status: 422, code: "bad".into(), message: "No.".into() }),
        });
        assert_eq!(s.more.price_display, PriceDisplay::Cents);
    }

    #[test]
    fn a_predictions_life_is_read_once_when_its_pane_opens() {
        let mut s = demo();
        s.select_prediction("pr_1".into());
        let life = s.more.odds.get("pr_1").and_then(|l| l.ready()).map(|d| (d.history.len(), d.moves.len()));
        assert!(life.is_some_and(|(h, m)| h > 100 && m == 3), "{life:?}");
        s.set_odds_window(OddsWindow::Day);
        s.set_odds_window(OddsWindow::Life);
        assert_eq!(s.more.odds.len(), 1);
    }

    #[test]
    fn the_record_is_asked_for_the_range_shown() {
        let mut s = demo();
        let week = s.more.record.as_ref().map(|(q, l)| (q.range, l.ready().map(|r| r.record.totals.line.count)));
        assert!(matches!(week, Some((RangeKey::Week, Some(n))) if n > 0), "{week:?}");
        s.set_range(RangeKey::All);
        let all = s.more.record.as_ref().and_then(|(_, l)| l.ready()).map(|r| r.record.totals.line.count);
        assert_eq!(all, Some(93));
        // An answer for a range no longer shown is dropped.
        let stale = RecordQuery { range: RangeKey::Month, custom: s.more.custom, tz: "UTC".into() };
        assert!(!s.apply_more(Answer::Record(stale, Box::new(Err(crate::api::Error::Transport("late".into()))))));
        assert!(s.more.record.as_ref().is_some_and(|(_, l)| l.ready().is_some()));
    }

    #[test]
    fn college_teams_load_with_league_settings() {
        let mut s = demo();
        s.open_settings_tab(SettingsTab::Leagues);
        assert!(s.more.college.ready().is_some_and(|l| l.iter().all(|f| f.league.is_college())));
    }

    #[test]
    fn a_custom_range_stays_in_order_and_never_passes_today() {
        let mut s = demo();
        let (a, b) = s.more.custom;
        s.shift_custom(false, 3);
        assert_eq!(s.more.custom.1, b, "today is the last day there is");
        s.shift_custom(true, 30);
        assert_eq!(s.more.custom.0, s.more.custom.1);
        s.shift_custom(true, -40);
        assert!(s.more.custom.0 < a);
    }
}
