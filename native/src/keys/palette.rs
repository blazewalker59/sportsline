//! ⌘K: Quick Jump. One fuzzy search over the screens, the commands that apply here (with their
//! keys), and what the loaded data names: Games, Teams, Players, Leagues, Predictions and
//! Matchups. ↑ ↓ move, Return opens, Esc closes (app keys in `keys::overlay_key`).

use std::collections::HashSet;

use rune::Tx;

use super::{Context, Menu, entries};
use crate::app::extras::SettingsTab;
use crate::app::{Load, State, Tab};

/// What a row is, as its leading tag says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Screen,
    Command,
    Game,
    Team,
    Player,
    League,
    Prediction,
    Matchup,
}

impl Kind {
    pub fn tag(self) -> &'static str {
        match self {
            Kind::Screen => "SCREEN",
            Kind::Command => "ACTION",
            Kind::Game => "GAME",
            Kind::Team => "TEAM",
            Kind::Player => "PLAYER",
            Kind::League => "LEAGUE",
            Kind::Prediction => "PREDICTION",
            Kind::Matchup => "MATCHUP",
        }
    }
}

/// Where a row goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Command(&'static str),
    Settings(SettingsTab),
    Game(String),
    /// A Player's latest Play: its Game, with the Play open.
    Play {
        game: String,
        item: String,
    },
    /// A Timeline Scope (a League, Following…).
    Scope(String),
    Standings(crate::api::League),
    Prediction(String),
    Matchup(String),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub kind: Kind,
    pub title: String,
    pub detail: String,
    /// The command's key, as shown ("⌘R").
    pub key: Option<String>,
    pub target: Target,
    /// The logo or face beside it.
    pub mark: Option<Mark>,
    score: i32,
}

/// What a row shows beside its name (`ui::images`).
#[derive(Clone, Debug)]
pub enum Mark {
    League(crate::api::League),
    Team(crate::api::TeamRef),
    Game(crate::api::TeamRef, crate::api::TeamRef),
    Player { name: String, team: Option<crate::api::TeamRef> },
}

/// Give the row `push` just added (if it did) its mark.
fn mark(out: &mut [Item], before: usize, mark: Mark) {
    if out.len() > before
        && let Some(it) = out.last_mut()
    {
        it.mark = Some(mark);
    }
}

/// How many rows the palette shows at most.
pub const MAX: usize = 50;

/// Fuzzy score of `query` in `text` (case-insensitive): every query character in order, more
/// for word starts, runs and an early start; None when they aren't all there.
pub fn fuzzy(query: &str, text: &str) -> Option<i32> {
    let q: Vec<char> = query.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let lower = text.to_lowercase();
    let mut score = 0;
    let mut at = 0;
    let mut prev: Option<usize> = None;
    for &c in &q {
        let i = (at..t.len()).find(|&i| t[i] == c)?;
        let word_start = i == 0 || !t[i - 1].is_alphanumeric();
        score += 1;
        if word_start {
            score += 8;
        }
        if prev.is_some_and(|p| p + 1 == i) {
            score += 5;
        }
        if let Some(p) = prev {
            score -= (i - p - 1).min(6) as i32;
        }
        prev = Some(i);
        at = i + 1;
    }
    let squashed: String = query.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    if lower.starts_with(&squashed) {
        score += 20;
    } else if lower.contains(&squashed) {
        score += 10;
    }
    Some(score)
}

/// `bias` orders rows with no query (screens, then this screen's commands); typed, the match
/// decides, with a little of it left to break near-ties.
fn push(out: &mut Vec<Item>, query: &str, (kind, title, detail): (Kind, String, String), key: Option<String>, target: Target, bias: i32) {
    if query.is_empty() {
        out.push(Item { kind, title, detail, key, target, mark: None, score: bias });
        return;
    }
    let score = match (fuzzy(query, &title), fuzzy(query, &format!("{title} {detail}"))) {
        (Some(a), _) => a * 2,
        (None, Some(b)) => b,
        (None, None) => return,
    };
    // A name typed in full wins, then names the query covers more of ("bo": BOS before Board as
    // Grid or Row).
    let exact = if title.eq_ignore_ascii_case(query.trim()) { 40 } else { 0 };
    let typed = query.trim().chars().count() as i32;
    let coverage = 12 * typed.min(40) / (title.chars().count() as i32).max(1);
    out.push(Item { kind, title, detail, key, target, mark: None, score: score + exact + coverage + bias / 5 });
}

/// The rows for `query`, best first. An empty query lists the screens and this screen's
/// commands; the data's names need a query.
pub fn items(s: &State, query: &str) -> Vec<Item> {
    let q = query.trim();
    let mut out = vec![];
    // Screens, as their Go items.
    for e in entries().iter().filter(|e| e.menu == Menu::Go && e.id().starts_with("go.") && !e.id().contains("region")) {
        if matches!(e.id(), "go.palette" | "go.back" | "go.forward") {
            continue;
        }
        push(&mut out, q, (Kind::Screen, e.name().to_string(), "Go to".into()), e.label(), Target::Command(e.id()), 30);
    }
    for (tab, name) in [
        (SettingsTab::Display, "Display Settings"),
        (SettingsTab::Keyboard, "Keyboard Settings"),
        (SettingsTab::Updates, "Update Settings"),
    ] {
        push(&mut out, q, (Kind::Screen, name.into(), "Settings".into()), None, Target::Settings(tab), 25);
    }
    // Commands that apply here (not the palette itself, Esc or the system's).
    let live: Vec<Context> = super::active_behind_overlays(s);
    for e in entries() {
        if !live.contains(&e.context) || e.menu == Menu::System || e.menu == Menu::Go {
            continue;
        }
        let here = matches!(e.context, Context::Screen(_) | Context::Pane(_));
        let detail = if here { e.context.title().to_string() } else { "Action".into() };
        push(&mut out, q, (Kind::Command, e.name().to_string(), detail), e.label(), Target::Command(e.id()), if here { 20 } else { 10 });
    }
    if q.is_empty() {
        out.sort_by_key(|a| std::cmp::Reverse(a.score));
        out.truncate(MAX);
        return out;
    }
    entities(s, q, &mut out);
    out.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.len().cmp(&b.title.len())));
    out.truncate(MAX);
    out
}

fn entities(s: &State, q: &str, out: &mut Vec<Item>) {
    // Leagues and Scopes (the Timeline's tabs and League row).
    if let Some(sc) = &s.scopes {
        for l in &sc.leagues {
            let n = out.len();
            push(out, q, (Kind::League, l.label.clone(), "Timeline".into()), None, Target::Scope(l.scope.clone()), 6);
            mark(out, n, Mark::League(l.league));
            let n = out.len();
            push(out, q, (Kind::League, format!("{} standings", l.label), "Timeline".into()), None, Target::Standings(l.league), 3);
            mark(out, n, Mark::League(l.league));
        }
        for t in sc.tabs.iter().filter(|t| t.scope != "all") {
            push(out, q, (Kind::Screen, format!("Timeline: {}", t.label), "Scope".into()), None, Target::Scope(t.scope.clone()), 4);
        }
    }
    // Games and their Teams.
    let mut teams = HashSet::new();
    for g in s.tl.ordered_games() {
        let name = |t: &crate::api::TeamRef| t.name.clone().unwrap_or_else(|| t.abbreviation.clone());
        let when = crate::ui::format::game_status(g);
        let n = out.len();
        push(
            out,
            q,
            (
                Kind::Game,
                format!("{} @ {}", g.away_team.abbreviation, g.home_team.abbreviation),
                format!("{} · {} · {} vs {}", g.league.label(), when, name(&g.away_team), name(&g.home_team)),
            ),
            None,
            Target::Game(g.id.clone()),
            2,
        );
        mark(out, n, Mark::Game(g.away_team.clone(), g.home_team.clone()));
        for t in [&g.away_team, &g.home_team] {
            if teams.insert(t.id.clone()) {
                let detail = format!("{} · {}", g.league.label(), t.abbreviation);
                let n = out.len();
                push(out, q, (Kind::Team, name(t), detail), None, Target::Game(g.id.clone()), 3);
                mark(out, n, Mark::Team(t.clone()));
            }
        }
    }
    // Players, at their latest Play.
    let mut players = HashSet::new();
    for it in s.tl.ordered() {
        for p in &it.players {
            if players.insert(p.id.clone()) {
                let team = s.tl.games.get(&it.game_id).map(|g| g.league.label()).unwrap_or_default();
                let n = out.len();
                push(
                    out,
                    q,
                    (Kind::Player, p.name.clone(), format!("{team} · {}", it.description)),
                    None,
                    Target::Play { game: it.game_id.clone(), item: it.id.clone() },
                    1,
                );
                mark(out, n, Mark::Player { name: p.name.clone(), team: None });
            }
        }
    }
    if let Load::Ready((p, _)) = &s.preds {
        for pr in &p.predictions {
            let detail = match pr.status.as_str() {
                "open" => "Open",
                "closed" => "Sold",
                _ => "Settled",
            }
            .to_string();
            push(out, q, (Kind::Prediction, pr.title.clone(), detail), None, Target::Prediction(pr.id.clone()), 1);
        }
    }
    if let Some(f) = s.fantasy.ready() {
        for l in &f.leagues {
            let detail = l.team_name.clone().unwrap_or_else(|| l.provider.to_uppercase());
            push(out, q, (Kind::Matchup, l.name.clone(), detail), None, Target::Matchup(l.id.clone()), 2);
        }
    }
}

/// Go where `target` goes (the palette is closed first).
pub fn open(s: &mut State, target: &Target, tx: &mut Tx) -> bool {
    s.keys.close_overlays();
    let opener = s.keys.opener.take();
    let done = match target {
        Target::Command(id) => {
            // Back where the palette opened, so the command sees the focus it would have.
            if let Some(o) = opener {
                tx.focus(o, tx.focus_visible());
            }
            super::run(s, id, tx)
        }
        Target::Settings(tab) => {
            s.open_settings_tab(*tab);
            true
        }
        Target::Game(id) => {
            s.go(Tab::Timeline);
            s.open_game(id.clone(), None);
            true
        }
        Target::Play { game, item } => {
            s.go(Tab::Timeline);
            s.open_game(game.clone(), None);
            s.play_open = Some(item.clone());
            true
        }
        Target::Scope(scope) => {
            s.go(Tab::Timeline);
            s.select_scope(scope);
            true
        }
        Target::Standings(league) => {
            s.go(Tab::Timeline);
            s.open_entity(crate::app::entity::Open::Standings(*league, None), Some(tx));
            true
        }
        Target::Prediction(id) => {
            s.go(Tab::Predictions);
            s.open_prediction(id.clone());
            tx.focus_when_shown(crate::app::commands::row_key(s, id), tx.focus_visible());
            true
        }
        Target::Matchup(id) => {
            s.go(Tab::Fantasy);
            if s.matchup_sel.as_deref() != Some(id) {
                s.select_matchup(id.clone());
            }
            true
        }
    };
    s.keys.history.observe(s.place());
    done
}

/// Return: open the highlighted row.
pub fn run_selected(s: &mut State, tx: &mut Tx) -> bool {
    let q = s.keys.palette_q.text.to_string();
    let rows = items(s, &q);
    let at = s.keys.palette_sel(&q, rows.len());
    match rows.get(at) {
        Some(it) => {
            let t = it.target.clone();
            open(s, &t, tx);
            true
        }
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_prefers_word_starts_and_runs() {
        assert!(fuzzy("ko", "Kansas City Chiefs").is_none() || fuzzy("kc", "Kansas City Chiefs") > fuzzy("ko", "Kansas City Chiefs"));
        assert!(fuzzy("kc", "Kansas City Chiefs").unwrap() > fuzzy("kc", "Back Court").unwrap_or(-99));
        assert!(fuzzy("refr", "Refresh").unwrap() > fuzzy("refr", "Show Prices as Multipliers").unwrap_or(-99));
        assert_eq!(fuzzy("xyz", "Refresh"), None);
        assert_eq!(fuzzy("", "anything"), Some(0));
        assert!(fuzzy("cash", "Cash Out…").unwrap() > fuzzy("cash", "Catch Up Show").unwrap_or(-99));
    }

    #[test]
    fn a_short_name_typed_nearly_in_full_beats_a_long_one_that_starts_the_same() {
        let mut out = vec![];
        push(&mut out, "bo", (Kind::Command, "Board as Grid or Row".into(), "Timeline".into()), None, Target::Command("x"), 20);
        push(&mut out, "bo", (Kind::Team, "BOS".into(), "NBA".into()), None, Target::Game("g".into()), 3);
        out.sort_by_key(|i| std::cmp::Reverse(i.score));
        assert_eq!(out[0].title, "BOS");
    }
}
