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

pub fn game_status(g: &GameSummary) -> String {
    match g.status.as_str() {
        "live" | "delayed" => g.situation.as_ref().map(|s| s.segment_label.clone()).unwrap_or_else(|| "LIVE".into()),
        "final" => "FINAL".into(),
        "scheduled" => DateTime::parse_from_rfc3339(&g.starts_at)
            .map(|t| t.with_timezone(&Local).format("%-I:%M %p").to_string())
            .unwrap_or_else(|_| "SCHEDULED".into()),
        s => s.to_uppercase(),
    }
}

/// A Game's Situation in words: its segment and the League-specific scalars.
pub fn situation_text(g: &GameSummary) -> String {
    let Some(sit) = &g.situation else { return game_status(g) };
    let mut parts = vec![sit.segment_label.clone()];
    if let Some(o) = sit.detail.as_object() {
        for (k, v) in o {
            match v {
                serde_json::Value::String(s) if k == "text" => parts.push(s.clone()),
                serde_json::Value::String(s) => parts.push(format!("{k} {s}")),
                serde_json::Value::Number(n) => parts.push(format!("{k} {n}")),
                serde_json::Value::Bool(true) => parts.push(k.clone()),
                _ => {}
            }
        }
    }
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
        assert_eq!(humanize("missed-shot"), "Missed shot");
    }
}
