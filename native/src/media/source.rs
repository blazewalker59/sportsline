//! Where an image's bytes come from. Logos and headshots are URLs on the Sources' CDNs (the
//! server stores them, the API hands them out); the app fetches them through sportsline.dev's own
//! `/logo` copy, as the web's share images do (src/lib/logoProxy.ts), and straight from the CDN
//! only when the copy refuses the host (a server from before it allowed it) or can't be reached.
//! Nothing outside the image hosts the web's CSP lists is ever fetched, and only over HTTPS.

use crate::api::League;

/// The image hosts the web shows images from (src/lib/securityHeaders.ts `IMAGE_HOSTS`, less
/// Google profile photos, which the app doesn't show). `/logo` copies each of these.
pub const HOSTS: [&str; 5] = ["a.espncdn.com", "www.mlbstatic.com", "img.mlbstatic.com", "assets.nhle.com", "sleepercdn.com"];

/// The server's logo copy (src/lib/logoProxy.ts `LOGO_PATH`).
pub const LOGO_PATH: &str = "/logo";

/// The host of an `https://` URL, lowercased, if it is one.
pub fn host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    // No userinfo, no port games: a plain host name only.
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host = authority.split(':').next()?.to_ascii_lowercase();
    Some(host)
}

/// Whether the app may show an image from `url` at all.
pub fn allowed(url: &str) -> bool {
    host(url).is_some_and(|h| HOSTS.contains(&h.as_str()))
}

/// The addresses to try for `url`, in order: the server's copy, then the CDN itself. Empty for a
/// URL the app won't fetch.
pub fn candidates(url: &str, base: &str) -> Vec<Source> {
    if !allowed(url) {
        return vec![];
    }
    let mut out = vec![];
    if !base.is_empty() {
        out.push(Source { url: proxied(url, base), proxy: true });
    }
    out.push(Source { url: url.to_string(), proxy: false });
    out
}

/// One address to try.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub url: String,
    /// The server's `/logo` copy (a 400 or 403 from it means "not this host": try the CDN).
    pub proxy: bool,
}

/// `url` through the server's `/logo` copy at `base`.
pub fn proxied(url: &str, base: &str) -> String {
    format!("{}{LOGO_PATH}?u={}", base.trim_end_matches('/'), encode_component(url))
}

/// JavaScript's `encodeURIComponent`, which the server's `URLSearchParams` reverses.
pub fn encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3 / 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The light-background mark for a dark-background logo URL, if the Source has one (port of
/// src/lib/brand/logos.ts `lightLogo`): the web shows it in light mode.
pub fn light_logo(url: &str) -> Option<String> {
    const SWAPS: [(&str, &str); 3] = [
        ("500-dark", "500"),                       // ESPN
        ("team-cap-on-dark", "team-cap-on-light"), // MLB
        ("_dark.svg", "_light.svg"),               // NHL
    ];
    SWAPS.iter().find(|(dark, _)| url.contains(dark)).map(|(dark, light)| url.replacen(dark, light, 1))
}

/// A League's mark (the web's LeagueLogo: ESPN's dark-background marks; the NCAA's for college).
pub fn league_logo(league: League) -> &'static str {
    match league {
        League::Mlb => "https://a.espncdn.com/combiner/i?img=/i/teamlogos/leagues/500-dark/mlb.png&w=80&h=80",
        League::Nba => "https://a.espncdn.com/combiner/i?img=/i/teamlogos/leagues/500-dark/nba.png&w=80&h=80",
        League::Nfl => "https://a.espncdn.com/combiner/i?img=/i/teamlogos/leagues/500-dark/nfl.png&w=80&h=80",
        League::Nhl => "https://a.espncdn.com/combiner/i?img=/i/teamlogos/leagues/500-dark/nhl.png&w=80&h=80",
        League::Cfb | League::Cbb => "https://a.espncdn.com/combiner/i?img=/i/espn/misc_logos/500/ncaa.png&w=80&h=80",
    }
}

/// A Fantasy Lineup Player's headshot (port of the web's `headshotOf`,
/// src/components/fantasy/format.ts): a D/ST (negative ESPN id) shows its Team's logo; another
/// provider's Player the headshot the server matched, if any; an ESPN Player ESPN's headshot.
/// `sport` is the league's (`football`, `basketball`, `baseball`).
pub fn fantasy_headshot(
    sport: &str,
    espn_id: Option<i64>,
    source_player_id: Option<&str>,
    headshot: Option<&str>,
    team_logo: Option<&str>,
) -> Option<String> {
    if espn_id.is_some_and(|id| id < 0) {
        return team_logo.map(str::to_string);
    }
    if source_player_id.is_some() {
        return headshot.map(str::to_string);
    }
    let league = match sport {
        "football" => "nfl",
        "basketball" => "nba",
        "baseball" => "mlb",
        _ => return headshot.map(str::to_string),
    };
    let id = espn_id?;
    Some(format!("https://a.espncdn.com/combiner/i?img=/i/headshots/{league}/players/full/{id}.png&w=96&h=70"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_image_hosts_are_fetched() {
        assert!(allowed("https://a.espncdn.com/combiner/i?img=/i/teamlogos/nfl/500-dark/kc.png&w=80&h=80"));
        assert!(allowed("https://ASSETS.nhle.com/logos/nhl/svg/TOR_dark.svg"));
        assert!(!allowed("http://a.espncdn.com/x.png"), "plain HTTP");
        assert!(!allowed("https://evil.example/x.png"));
        assert!(!allowed("https://a.espncdn.com@evil.example/x.png"), "userinfo");
        assert!(!allowed("https://a.espncdn.com.evil.example/x.png"));
        assert!(!allowed("file:///etc/passwd"));
        assert!(candidates("https://evil.example/x.png", "https://sportsline.dev").is_empty());
    }

    #[test]
    fn the_servers_copy_comes_first_then_the_cdn() {
        let url = "https://www.mlbstatic.com/team-logos/team-cap-on-dark/147.svg";
        let c = candidates(url, "https://sportsline.dev/");
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].url, "https://sportsline.dev/logo?u=https%3A%2F%2Fwww.mlbstatic.com%2Fteam-logos%2Fteam-cap-on-dark%2F147.svg");
        assert!(c[0].proxy);
        assert_eq!(c[1], Source { url: url.into(), proxy: false });
        assert_eq!(candidates(url, "").len(), 1, "no server: the CDN only");
    }

    #[test]
    fn encodes_like_encode_uri_component() {
        assert_eq!(encode_component("a b&c=d/é?"), "a%20b%26c%3Dd%2F%C3%A9%3F");
        assert_eq!(encode_component("A-z_0.9!~*'()"), "A-z_0.9!~*'()");
    }

    #[test]
    fn fantasy_headshots_follow_the_web() {
        assert_eq!(
            fantasy_headshot("football", Some(3139477), None, None, None).as_deref(),
            Some("https://a.espncdn.com/combiner/i?img=/i/headshots/nfl/players/full/3139477.png&w=96&h=70")
        );
        assert_eq!(fantasy_headshot("football", Some(-16012), None, None, Some("https://x/kc.png")).as_deref(), Some("https://x/kc.png"));
        assert_eq!(
            fantasy_headshot("basketball", Some(0), Some("4881"), Some("https://h/1.png"), None).as_deref(),
            Some("https://h/1.png")
        );
        assert_eq!(fantasy_headshot("basketball", Some(0), Some("4881"), None, None), None);
        assert_eq!(fantasy_headshot("baseball", None, None, None, None), None);
    }

    #[test]
    fn light_marks_follow_the_web() {
        assert_eq!(
            light_logo("https://a.espncdn.com/combiner/i?img=/i/teamlogos/nfl/500-dark/kc.png&w=80&h=80").as_deref(),
            Some("https://a.espncdn.com/combiner/i?img=/i/teamlogos/nfl/500/kc.png&w=80&h=80")
        );
        assert_eq!(
            light_logo("https://www.mlbstatic.com/team-logos/team-cap-on-dark/147.svg").as_deref(),
            Some("https://www.mlbstatic.com/team-logos/team-cap-on-light/147.svg")
        );
        assert_eq!(
            light_logo("https://assets.nhle.com/logos/nhl/svg/TOR_dark.svg").as_deref(),
            Some("https://assets.nhle.com/logos/nhl/svg/TOR_light.svg")
        );
        assert_eq!(light_logo("https://img.mlbstatic.com/mlb-photos/x.png"), None);
    }
}
