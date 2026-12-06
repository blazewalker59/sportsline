//! Turning API values into what the screens print.

use chrono::{DateTime, Local, Utc};
use rune::Color;

use super::theme::{Sig, rgb};
use crate::api::{GameSummary, League, TeamRef};

pub fn team_color(t: &TeamRef) -> Color {
    t.colors.as_ref().and_then(|c| u32::from_str_radix(c.primary.trim_start_matches('#'), 16).ok()).map(rgb).unwrap_or(rgb(0x6b6b6b))
}

pub fn league_color(l: League) -> Color {
    match l {
        League::Mlb => rgb(0x2b5fa8),
        League::Nba => rgb(0xc9082a),
        League::Nfl => rgb(0x013369),
        League::Nhl => rgb(0x8a8d8f),
        League::Cfb | League::Cbb => rgb(0x6b4f2a),
    }
}

/// `missed-shot` → `Missed shot`
pub fn humanize(s: &str) -> String {
    let t = s.replace(['-', '_'], " ");
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// How long ago, compactly: now, 4m, 2h, 3d.
pub fn ago(iso: &str) -> String {
    let Ok(t) = DateTime::parse_from_rfc3339(iso) else { return String::new() };
    let m = (Utc::now() - t.with_timezone(&Utc)).num_minutes();
    match m {
        ..=0 => "now".into(),
        1..=59 => format!("{m}m"),
        60..=1439 => format!("{}h", m / 60),
        _ => format!("{}d", m / 1440),
    }
}

/// A score or stat as the API sends it (whole numbers without ".0").
pub fn num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n:.1}") }
}

/// The noun for a count: `one` for exactly 1, else `many` (the web's `plural`).
pub fn plural<'a>(n: f64, one: &'a str, many: &'a str) -> &'a str {
    if n == 1.0 { one } else { many }
}

/// An instant as Sources write it: RFC 3339 ("2026-12-06T18:00:00Z"), or ESPN's without
/// seconds ("2026-12-06T18:00Z"), or a bare UTC date-time ("2026-12-06 18:00:00").
pub fn parse_instant(s: &str) -> Option<DateTime<Utc>> {
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return Some(t.with_timezone(&Utc));
    }
    for f in ["%Y-%m-%dT%H:%M%#z", "%Y-%m-%dT%H:%M:%S%.f%#z", "%Y-%m-%d %H:%M:%S%.f%#z", "%Y-%m-%d %H:%M%#z"] {
        if let Ok(t) = DateTime::parse_from_str(s, f) {
            return Some(t.with_timezone(&Utc));
        }
    }
    let bare = s.trim_end_matches('Z');
    ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M"]
        .iter()
        .find_map(|f| chrono::NaiveDateTime::parse_from_str(bare, f).ok())
        .map(|n| n.and_utc())
}

/// When a Game starts, on this Mac's clock: "1:00 PM" today, else "Sun 1:00 PM" (the web's
/// `clockTime` and `weekdayTime`).
pub fn start_time(starts_at: &str) -> Option<String> {
    let t = parse_instant(starts_at)?.with_timezone(&Local);
    let today = Local::now().date_naive();
    Some(if t.date_naive() == today { t.format("%-I:%M %p").to_string() } else { t.format("%a %-I:%M %p").to_string() })
}

/// A Game's state in a word or two (the web's `gameStatusLabel`): its segment while live,
/// Final, Ppd, or when it starts.
pub fn game_status(g: &GameSummary) -> String {
    match g.status.as_str() {
        "live" => g.situation.as_ref().map(|s| s.segment_label.clone()).unwrap_or_else(|| "LIVE".into()),
        "delayed" => "DELAYED".into(),
        "final" => "FINAL".into(),
        "postponed" => "PPD".into(),
        _ => start_time(&g.starts_at).unwrap_or_else(|| "SOON".into()),
    }
}

/// A Game's Situation in words: its segment and the League-specific scalars.
pub fn situation_text(g: &GameSummary) -> String {
    let Some(sit) = &g.situation else { return game_status(g) };
    let mut parts = vec![sit.segment_label.clone()];
    parts.extend(sit.detail.iter().flat_map(|d| d.parts()));
    parts.join(" · ")
}

pub fn pct(c: f64) -> String {
    format!("{}%", (c * 100.0).round())
}

pub fn money(d: f64) -> String {
    let cents = (d.abs() * 100.0).round() as i64;
    let dollars = cents / 100;
    let mut s = dollars.to_string();
    let mut i = s.len() as isize - 3;
    while i > 0 {
        s.insert(i as usize, ',');
        i -= 3;
    }
    format!("${s}.{:02}", cents % 100)
}

/// +$3.40 / −$1.10
pub fn signed(d: f64) -> String {
    format!("{}{}", if d >= 0.0 { "+" } else { "−" }, money(d))
}

pub fn tone(d: f64, k: Sig) -> Color {
    if d > 0.0 {
        k.gain
    } else if d < 0.0 {
        k.live
    } else {
        k.muted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_and_numbers() {
        assert_eq!(money(1489.0), "$1,489.00");
        assert_eq!(signed(-0.53), "−$0.53");
        assert_eq!(signed(1234567.891), "+$1,234,567.89");
        assert_eq!(num(3.0), "3");
        assert_eq!(num(87.4), "87.4");
        assert_eq!(pct(0.535), "54%");
        assert_eq!(plural(1.0, "contract", "contracts"), "contract");
        assert_eq!(plural(1.5, "contract", "contracts"), "contracts");
        assert_eq!(plural(0.0, "GAME", "GAMES"), "GAMES");
    }

    #[test]
    fn start_times_read_every_way_sources_write_them() {
        let want = DateTime::parse_from_rfc3339("2026-12-06T18:00:00Z").map(|t| t.with_timezone(&Utc)).ok();
        for s in ["2026-12-06T18:00:00Z", "2026-12-06T18:00Z", "2026-12-06T18:00:00.000Z", "2026-12-06 18:00:00", "2026-12-06T13:00-05:00"]
        {
            assert_eq!(parse_instant(s), want, "{s}");
        }
        assert_eq!(parse_instant("soon"), None);
        // A scheduled Game says when it starts, never "SCHEDULED".
        let mut g = crate::demo::games().into_iter().next().expect("a Game");
        g.status = "scheduled".into();
        g.starts_at = "2026-12-06T18:00Z".into();
        let shown = game_status(&g);
        assert!(shown.ends_with(" AM") || shown.ends_with(" PM"), "{shown}");
        g.starts_at = Local::now().with_timezone(&Utc).format("%Y-%m-%dT%H:%MZ").to_string();
        assert_eq!(game_status(&g).split(' ').count(), 2, "today: no weekday, {}", game_status(&g));
    }
}
