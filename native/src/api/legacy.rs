//! Fallback for a server from before Scopes on the server (c003397): it answers `scope=` with
//! 400 and has no `/timeline/scopes`. Then the app offers All and the League row, asked for by
//! `follows=` built here as the web app built them; Following, Predictions and Fantasy need the
//! newer server. Delete once every server the app talks to has Scopes.

use super::{League, Me, ScopeLeague, ScopeTab, TimelineScopes};

/// All and the League row, from `/me`: the Viewer's order, hidden Leagues and college left out
/// (college comes in only as opted-in Games, which the old API can't express).
pub fn scopes(me: &Me) -> TimelineScopes {
    let leagues: Vec<League> = me.leagues.order.iter().copied().filter(|l| !l.is_college() && !me.leagues.hidden.contains(l)).collect();
    TimelineScopes {
        default: "all".into(),
        tabs: vec![ScopeTab { tab: "all".into(), scope: "all".into(), label: "All".into(), setup: None }],
        leagues: leagues
            .iter()
            .map(|l| ScopeLeague { scope: format!("league:{}", l.slug()), league: *l, label: l.label().into() })
            .collect(),
    }
}

/// The Follows an old server takes for `scope`: All is every League in the row, a League
/// itself. Other Scopes can't be asked for.
pub fn follows(scope: &str, scopes: &TimelineScopes) -> Option<String> {
    match scope {
        "all" => Some(scopes.leagues.iter().map(|l| l.scope.as_str()).collect::<Vec<_>>().join(",")),
        s if s.starts_with("league:") && scopes.leagues.iter().any(|l| l.scope == s) => Some(s.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_and_leagues_without_hidden_or_college() {
        let me: Me = serde_json::from_value(serde_json::json!({
            "viewer": { "id": "v", "name": "V" }, "follows": [], "readAt": null,
            "leagues": { "order": ["nhl", "cfb", "nba", "mlb"], "hidden": ["mlb"] }
        }))
        .expect("me");
        let s = scopes(&me);
        assert_eq!(s.default, "all");
        assert_eq!(s.leagues.iter().map(|l| l.scope.as_str()).collect::<Vec<_>>(), ["league:nhl", "league:nba"]);
        assert_eq!(follows("all", &s).as_deref(), Some("league:nhl,league:nba"));
        assert_eq!(follows("league:nba", &s).as_deref(), Some("league:nba"));
        assert_eq!(follows("following", &s), None);
        assert_eq!(follows("league:mlb", &s), None, "hidden");
    }
}
