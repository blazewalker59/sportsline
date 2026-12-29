//! A Play's description as the web's chat writes it (src/lib/timeline/format.ts and
//! PlayText.tsx): each Player's name in their Team's color, the result bold, the filler faded.
//! Names come from the Play's Involved Players, never guessed, and a tap on one opens that Player.

use std::sync::OnceLock;

use regex_lite::Regex;
use rune::{Color, El, Link, LinkPaint, Span, Tx};

use super::nav::{self, Page};
use crate::api::{League, Side, TimelineItem};
use crate::app::State;
use crate::ui::signal::{readable, srgb_mix, team_ink};
use crate::ui::theme::Sig;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Plain,
    Player,
    Result,
    Flag,
    Place,
    Aside,
}

/// Bytes `start..end` of the text, styled one way. `muted`: inside a parenthesised aside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
    pub muted: bool,
    pub side: Option<Side>,
    /// Which of the Players it names.
    pub who: Option<usize>,
}

const FLAGS: &[&str] = &[
    r"\bPENALTY on [A-Z]{2,3}\b",
    r"\bPENALTY [A-Z][A-Z&]+\b",
    r"\bNO PLAY\b",
    r"\bPenalty\b",
    r"\b(?:flagrant foul type [12]|technical foul)\b",
    r"\b(?:shooting|personal|offensive|loose ball|personal take|transition take|take|away from play|clear path) foul\b",
    r"\b(?:defensive )?goaltending\b",
];

fn results(l: League) -> &'static [&'static str] {
    match l {
        League::Nfl => &[
            r"\bfor (?:-?\d+ yards?|no gain)\b",
            r"\bTOUCHDOWN\b",
            r"\bis (?:GOOD|No Good|NO GOOD)\b",
            r"\bINTERCEPTED\b",
            r"\bFUMBLES\b",
            r"\bsacked\b",
            r"\bincomplete\b",
            r"\bATTEMPT (?:SUCCEEDS|FAILS)\b",
            r"\bSAFETY\b",
        ],
        League::Cfb => &[
            r"\bfor (?:\d+ yards? (?:gain|loss)|loss of \d+ yards?|no gain)\b",
            r"\bfor -?\d+ yards?\b",
            r"\breturn (?:for loss of )?\d+ yards?\b",
            r"\bTOUCHDOWN\b",
            r"\bGOOD\b",
            r"\b(?:MISSED|BLOCKED)\b",
            r"\bkick attempt (?:good|failed|missed|blocked)\b",
            r"\b(?:intercepted|INTERCEPTED)\b",
            r"\bfumbled\b",
            r"\bsacked\b",
            r"\bincomplete\b",
            r"\bTouchback\b",
            r"\bSAFETY\b",
        ],
        League::Mlb => &[
            r"\b(?:homers|singles|doubles|triples|scores|walks|intentionally walks)\b",
            r"\bstrikes out(?: swinging| looking| on a foul tip)?\b",
            r"\b(?:grounds|flies|lines|pops) out\b",
            r"\bgrounds into an? (?:double|triple|force) (?:play|out)\b",
            r"\bcalled out on strikes\b",
            r"\bout on a sacrifice (?:fly|bunt)\b",
            r"\bhit by (?:a )?pitch\b",
            r"\bsteals\b",
            r"\bcaught stealing\b",
            r"\breaches on (?:a|an) [a-z]+ error\b",
        ],
        League::Nhl => &[
            r"\bgoal\b",
            r"\bwins the faceoff\b",
            r"\bmisses\b",
            r"\bhits\b",
            r"\b(?:giveaway|takeaway)\b",
            r"\bshot blocked\b",
            r"\bsaved by\b",
            r"\bis stopped\b",
        ],
        League::Nba | League::Cbb => &[
            r"\b(?:makes|misses|blocks)\b",
            r"\b(?:defensive|offensive)(?: team)? rebound\b",
            r"\b(?:bad pass|lost ball|traveling|shot clock|out of bounds)?\s?turnover\b",
            r"\benters the game for\b",
        ],
    }
}

fn places(l: League) -> &'static [&'static str] {
    match l {
        League::Nfl => &[r"\b(?:ob at|pushed ob at|ran ob at|to|at)\s+(?:[A-Z]{2,3} \d{1,2}|50)\b"],
        League::Cfb => {
            &[r"\b(?:to|at) the (?:[A-Z][A-Z&]+ \d{1,2}|end zone|50)\b", r"\b(?:caught |thrown )?(?:at|to) [A-Z][A-Z&]+ \d{1,2}\b"]
        }
        League::Mlb => &[
            r"\bon an? (?:fly ball|line drive|sharp line drive|soft line drive|ground ball|sharp ground ball|soft ground ball|pop up|bunt)\b[^.]*",
            r"\bto (?:1st|2nd|3rd)\b",
        ],
        League::Nhl | League::Nba | League::Cbb => &[],
    }
}

/// A League's patterns in the order they claim text: flags, results, places.
fn patterns(l: League) -> &'static [(Regex, Kind)] {
    static ALL: [OnceLock<Vec<(Regex, Kind)>>; 5] = [const { OnceLock::new() }; 5];
    let i = match l {
        League::Nfl => 0,
        League::Cfb => 1,
        League::Mlb => 2,
        League::Nhl => 3,
        League::Nba | League::Cbb => 4,
    };
    ALL[i].get_or_init(|| {
        let of = |list: &[&str], kind| list.iter().map(|p| (re(p), kind)).collect::<Vec<_>>();
        [of(FLAGS, Kind::Flag), of(results(l), Kind::Result), of(places(l), Kind::Place)].concat()
    })
}

fn re(p: &str) -> Regex {
    Regex::new(p).expect("a pattern that compiles")
}

/// Formation tags and crew credits add nothing to a chat message.
pub fn clean(description: &str, league: League) -> String {
    if league != League::Nfl {
        return description.trim().to_string();
    }
    static NOISE: OnceLock<[(Regex, &str); 4]> = OnceLock::new();
    let noise = NOISE.get_or_init(|| {
        [
            (re(r"^(?i:\s*\([^)]*(?:Shotgun|Huddle|formation|Pistol)[^)]*\))+\s*"), ""),
            (re(r"(?:^|\s)[A-Z]\.[A-Za-z'.-]+ reported in as eligible\.\s*"), " "),
            (re(r",\s*(?:Center|Holder)-[A-Z]\.[A-Za-z'-]+"), ""),
            (re(r"\s{2,}"), " "),
        ]
    });
    noise.iter().fold(description.to_string(), |t, (r, with)| r.replace_all(&t, *with).into_owned()).trim().to_string()
}

/// The ways a Source writes a name: "Matthew Stafford", "M.Stafford", "M. Stafford".
fn name_forms(name: &str) -> Vec<String> {
    let parts: Vec<&str> = name.split_whitespace().collect();
    let mut out = vec![name.to_string()];
    if let [first, rest @ ..] = &parts[..]
        && !rest.is_empty()
        && let Some(i) = first.chars().next()
    {
        let rest = rest.join(" ");
        out.push(format!("{i}.{rest}"));
        out.push(format!("{i}. {rest}"));
    }
    out
}

/// `text` (already `clean`ed) in styled pieces, end to end.
pub fn segments(text: &str, league: League, players: &[(&str, Option<Side>)]) -> Vec<Segment> {
    let mut kind: Vec<Option<Kind>> = vec![None; text.len()];
    let mut who: Vec<Option<usize>> = vec![None; text.len()];
    let mut muted = vec![false; text.len()];
    static ASIDE: OnceLock<Regex> = OnceLock::new();
    for m in ASIDE.get_or_init(|| re(r"\([^()]*\)")).find_iter(text) {
        muted[m.range()].fill(true);
    }
    // Longest first across everyone, so a full name wins over a shorter one inside it.
    let mut forms: Vec<(String, usize)> = players
        .iter()
        .enumerate()
        .flat_map(|(i, (n, _))| name_forms(n).into_iter().map(move |f| (f, i)))
        .filter(|f| !f.0.is_empty())
        .collect();
    forms.sort_by_key(|f| std::cmp::Reverse(f.0.chars().count()));
    for (form, player) in &forms {
        for (at, _) in text.match_indices(form.as_str()) {
            let end = at + form.len();
            let inside = text[..at].chars().next_back().is_some_and(|c| c.is_alphabetic() || c == '.')
                || text[end..].chars().next().is_some_and(char::is_alphabetic);
            if !inside && kind[at].is_none() {
                kind[at..end].fill(Some(Kind::Player));
                who[at..end].fill(Some(*player));
            }
        }
    }
    for (r, as_) in patterns(league) {
        for m in r.find_iter(text) {
            kind[m.range()].iter_mut().filter(|k| k.is_none()).for_each(|k| *k = Some(*as_));
        }
    }
    let mut out: Vec<Segment> = vec![];
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        let k = kind[i].unwrap_or(if muted[i] { Kind::Aside } else { Kind::Plain });
        match out.last_mut() {
            Some(l) if (l.kind, l.muted, l.who) == (k, muted[i], who[i]) => l.end = end,
            _ => {
                let side = who[i].and_then(|p| players[p].1);
                out.push(Segment { start: i, end, kind: k, muted: muted[i], side, who: who[i] })
            }
        }
    }
    out
}

/// Which Team a Player is on, from their part in the Play (sides.ts `playerSide`): a Play names
/// only its acting Team, and a tackler or goalie is on the other one.
fn player_side(it: &TimelineItem, role: &str) -> Option<Side> {
    let acting = it.side?;
    let other = if acting == Side::Home { Side::Away } else { Side::Home };
    let play = it.play_type.as_deref().unwrap_or("");
    let when = |opponent: bool| Some(if opponent { other } else { acting });
    match it.league {
        League::Nfl | League::Cfb => {
            // The Source credits the Team that ends up with the ball; the roles are the snapping Team's.
            let p = play.to_lowercase();
            let flipped =
                ["interception", "fumble recovery (opponent)", "fumble return", "kickoff", "punt", "blocked"].iter().any(|w| p.contains(w));
            let (offense, defense) = if flipped { (other, acting) } else { (acting, other) };
            match role {
                "tackler" | "assistedBy" if flipped => Some(offense),
                "passer" | "receiver" | "rusher" | "kicker" | "punter" | "holder" | "snapper" | "fumbler" | "patPasser" | "patScorer"
                | "patRusher" => Some(offense),
                "tackler" | "assistedBy" | "sackedBy" | "sacker" | "passDefender" | "defender" | "interceptor" | "returner"
                | "recoverer" | "forcedBy" | "blocker" => Some(defense),
                "scorer" => Some(if flipped { defense } else { offense }),
                _ => None,
            }
        }
        League::Nhl if play == "blocked-shot" => when(role == "shooter"),
        League::Nhl => when(matches!(role, "goalie" | "loser" | "hittee" | "drew penalty")),
        League::Mlb => when(matches!(role, "pitcher" | "fielder")),
        League::Nba | League::Cbb => when(matches!(role, "blocker" | "steal")),
    }
}

/// The Play's text in pieces.
fn parse(it: &TimelineItem) -> (String, Vec<Segment>) {
    let line = clean(&it.description, it.league);
    let players: Vec<(&str, Option<Side>)> = it.players.iter().map(|p| (p.name.as_str(), player_side(it, &p.role))).collect();
    let segs = segments(&line, it.league, &players);
    (line, segs)
}

/// A tap on a Player's name opens them; anywhere else on the text is its container's. `words`
/// has the Play's text `lead` bytes in.
fn linked(mut words: El, it: &TimelineItem, segs: &[Segment], lead: usize, ink: Color) -> El {
    for s in segs {
        let Some(p) = s.who.and_then(|i| it.players.get(i)).filter(|p| !p.id.is_empty()) else { continue };
        let link = Link::new(lead + s.start..lead + s.end, p.id.clone()).label(p.name.clone());
        words = words.link(link.pressed(LinkPaint::new().bg(ink.alpha(0.12)).underline(ink)));
    }
    words.on_link(|s: &mut State, id: &str, tx: &mut Tx| nav::open(s, Page::Player(id.to_string()), tx))
}

/// Names on a card of one ink: bold, and each opens its Player.
pub fn on_card(words: El, it: &TimelineItem, ink: Color) -> El {
    let (_, segs) = parse(it);
    let names = segs.iter().filter(|s| s.who.is_some());
    let bold = names.map(|s| Span { color: Some(ink), ..Span::new(s.start, s.end).weight(700.0) }).collect::<Vec<_>>();
    linked(words.spans(bold), it, &segs, 0, ink)
}

/// The Play's text and its styling, starting `lead` bytes into the line it goes in, and what makes
/// its names open their Players. Drawn over `on`, which every name can be read against.
pub fn styled(it: &TimelineItem, lead: usize, on: Color, k: Sig) -> (String, Vec<Span>, impl FnOnce(El) -> El + '_) {
    let (line, segs) = parse(it);
    let ink = |side: Option<Side>| {
        let team = if side? == Side::Home { &it.home_team } else { &it.away_team };
        team_ink(team.colors.as_ref(), k)
    };
    let spans = segs
        .iter()
        .map(|s| {
            let (color, weight): (Color, f32) = match s.kind {
                Kind::Player => {
                    let c = ink(s.side).unwrap_or(k.fg);
                    (readable(if s.muted { srgb_mix(on, c, 0.8) } else { c }, on), 700.0)
                }
                Kind::Result => (k.fg, 700.0),
                Kind::Flag => (k.warning, 700.0),
                // A little darker than the web's 55% and 50%: Inter is thinner drawn this way.
                Kind::Plain | Kind::Place => (k.fg.alpha(0.62), 400.0),
                Kind::Aside => (k.fg.alpha(0.55), 400.0),
            };
            Span { color: Some(color), ..Span::new(lead + s.start, lead + s.end).weight(weight) }
        })
        .collect();
    (line, spans, move |words| linked(words, it, &segs, lead, k.fg))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(text: &str, l: League, names: &[&str]) -> (String, Vec<(Kind, String, bool)>) {
        let line = clean(text, l);
        let players: Vec<_> = names.iter().map(|n| (*n, None)).collect();
        let segs = segments(&line, l, &players);
        assert_eq!(segs.iter().map(|s| &line[s.start..s.end]).collect::<String>(), line);
        let styled = segs.iter().filter(|s| !matches!(s.kind, Kind::Plain | Kind::Aside));
        (line.clone(), styled.map(|s| (s.kind, line[s.start..s.end].trim().to_string(), s.muted)).collect())
    }

    // The web's own cases (src/__tests__/lib/timeline/format.test.ts).
    #[test]
    fn football_drops_formations_and_mutes_the_tackler() {
        let (line, got) = cut(
            "(No Huddle, Shotgun) M.Stafford pass deep right to K.Mumpfield to LA 43 for 21 yards (B.Jones).",
            League::Nfl,
            &["Matthew Stafford", "Konata Mumpfield", "Brandon Jones"],
        );
        assert_eq!(line, "M.Stafford pass deep right to K.Mumpfield to LA 43 for 21 yards (B.Jones).");
        let want = [
            (Kind::Player, "M.Stafford", false),
            (Kind::Player, "K.Mumpfield", false),
            (Kind::Place, "to LA 43", false),
            (Kind::Result, "for 21 yards", false),
            (Kind::Player, "B.Jones", true),
        ];
        assert_eq!(got, want.map(|(k, t, m)| (k, t.to_string(), m)));
        let (line, _) = cut("C.Santos extra point is GOOD, Center-S.Daly, Holder-T.Taylor.", League::Nfl, &["Cairo Santos"]);
        assert_eq!(line, "C.Santos extra point is GOOD.");
    }

    #[test]
    fn baseball_marks_who_what_and_where() {
        let (_, got) = cut(
            "Drake Baldwin doubles (1) on a fly ball to right fielder Bryce Harper. Sean Murphy scores. Ha-Seong Kim to 3rd.",
            League::Mlb,
            &["Drake Baldwin", "Bryce Harper", "Sean Murphy", "Ha-Seong Kim"],
        );
        let want = [
            (Kind::Player, "Drake Baldwin"),
            (Kind::Result, "doubles"),
            (Kind::Place, "on a fly ball to right fielder"),
            (Kind::Player, "Bryce Harper"),
            (Kind::Player, "Sean Murphy"),
            (Kind::Result, "scores"),
            (Kind::Player, "Ha-Seong Kim"),
            (Kind::Place, "to 3rd"),
        ];
        assert_eq!(got, want.map(|(k, t)| (k, t.to_string(), false)));
    }

    #[test]
    fn a_name_inside_a_word_is_not_a_player_and_accents_hold() {
        let (_, got) = cut("Walker Jenkins grounds out.", League::Mlb, &["Walker Jenkins", "Jen Out"]);
        assert_eq!(got, [(Kind::Player, "Walker Jenkins".into(), false), (Kind::Result, "grounds out".into(), false)]);
        let (_, got) = cut("Juraj Slafkovský's shot blocked by CBJ", League::Nhl, &["Juraj Slafkovský"]);
        assert_eq!(got, [(Kind::Player, "Juraj Slafkovský".into(), false), (Kind::Result, "shot blocked".into(), false)]);
    }
}
