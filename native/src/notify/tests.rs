use super::*;
use crate::api::{BasketballPlay, Credit, FootballPlay, HockeyPlay, Player, Score, TeamRef};

fn now() -> i64 {
    epoch_ms("2026-12-05T12:00:00Z")
}

fn team(id: &str, abbr: &str) -> TeamRef {
    TeamRef { id: id.into(), abbreviation: abbr.into(), logo_url: None, colors: None, rank: None, conference: None, name: None }
}

/// A fresh NFL touchdown catch by pl_1 for the home team.
fn item() -> TimelineItem {
    TimelineItem {
        id: "it_1".into(),
        game_id: "gm_1".into(),
        league: League::Nfl,
        sports_day: "2026-12-05".into(),
        kind: ItemKind::Play,
        side: Some(crate::api::Side::Home),
        sequence: 1.0,
        occurred_at: "2026-12-05T11:59:00Z".into(),
        segment_label: "Q4 2:00".into(),
        score: Score { away: 20.0, home: 21.0 },
        away_team: team("tm_a", "DAL"),
        home_team: team("tm_b", "PHI"),
        description: "(Shotgun) J.Hurts pass short right to A.Brown for 30 yards, TOUCHDOWN.".into(),
        play_type: Some("Passing Touchdown".into()),
        significance: Some(Significance::Scoring),
        milestone: None,
        status: ItemStatus::Active,
        revised_at: None,
        revised_facts: vec![],
        overturn_of: None,
        players: vec![
            Player { id: "pl_qb".into(), name: "Jalen Hurts".into(), role: "passer".into() },
            Player { id: "pl_1".into(), name: "A.J. Brown".into(), role: "receiver".into() },
        ],
        headline: None,
        summary: None,
        detail: Some(PlayDetail::Nfl(FootballPlay { yards: Some(30.0), ..FootballPlay::default() })),
        reactions: None,
        stakes: None,
    }
}

fn final_item() -> TimelineItem {
    let mut f = item();
    f.id = "it_final".into();
    f.kind = ItemKind::Milestone;
    f.milestone = Some("final".into());
    f.significance = None;
    f.players = vec![];
    f.description = "Final: PHI 21, DAL 20".into();
    f
}

fn levels(following: FollowingLevel, predictions: PredictionLevel, fantasy: FantasyLevel) -> AlertLevels {
    AlertLevels { following, predictions, fantasy }
}

fn starter(id: &str, side: Side) -> Starter {
    Starter { player_id: id.into(), side, matchup: Some("Sunday Scaries 87.4–76".into()), league_id: "fl_1".into() }
}

fn allowed() -> Notify {
    Notify { permission: Permission::Allowed, ..Default::default() }
}

fn upsert(i: TimelineItem) -> TimelineEvent {
    TimelineEvent::Upsert { item: Box::new(i) }
}

#[test]
fn levels_decode_and_encode_the_contract() {
    let l: AlertLevels = serde_json::from_str(r#"{"following":"finals","predictions":"scores","fantasy":"mine"}"#).unwrap();
    assert_eq!(l, levels(FollowingLevel::Finals, PredictionLevel::Scores, FantasyLevel::Mine));
    assert_eq!(serde_json::to_value(l).unwrap(), serde_json::json!({"following":"finals","predictions":"scores","fantasy":"mine"}));
    assert_eq!(AlertLevels::default(), levels(FollowingLevel::Scores, PredictionLevel::Key, FantasyLevel::Key));
    assert!(serde_json::from_str::<AlertLevels>(r#"{"following":"all","predictions":"key","fantasy":"key"}"#).is_err());
}

#[test]
fn following_sends_scores_finals_only_or_nothing() {
    let it = item();
    assert!(is_following_alertable(&it, FollowingLevel::Scores, now()));
    assert!(!is_following_alertable(&it, FollowingLevel::Finals, now()));
    assert!(!is_following_alertable(&it, FollowingLevel::Off, now()));
    let mut old = item();
    old.occurred_at = "2026-12-05T11:44:00Z".into();
    assert!(!is_following_alertable(&old, FollowingLevel::Scores, now()), "16 minutes old is history");
    let f = final_item();
    assert!(is_following_alertable(&f, FollowingLevel::Scores, now()));
    assert!(is_following_alertable(&f, FollowingLevel::Finals, now()));
    assert!(!is_following_alertable(&f, FollowingLevel::Off, now()));
    let mut routine = item();
    routine.significance = Some(Significance::Routine);
    assert!(!is_following_alertable(&routine, FollowingLevel::Scores, now()));
    let mut overturned = item();
    overturned.status = ItemStatus::Overturned;
    assert!(!is_following_alertable(&overturned, FollowingLevel::Scores, now()));
}

#[test]
fn basketball_only_interrupts_close_and_late() {
    let mut it = item();
    it.league = League::Nba;
    it.score = Score { away: 100.0, home: 103.0 };
    for (seg, late) in [
        ("Q4 1:00", true),
        ("OT 2:00", true),
        ("2OT 0:30", true),
        ("H2 5:00", true),
        ("Q1 5:00", false),
        ("Q3 0:01", false),
        ("Q40", false),
    ] {
        it.segment_label = seg.into();
        assert_eq!(nba_clutch(&it), late, "{seg}");
    }
    it.segment_label = "Q4 1:00".into();
    it.score = Score { away: 90.0, home: 110.0 };
    assert!(!nba_clutch(&it), "a blowout never interrupts");
    it.league = League::Nfl;
    assert!(nba_clutch(&it), "outside basketball it always does");
}

#[test]
fn predictions_alert_on_plays_only_at_every_score() {
    let it = item();
    assert!(is_prediction_play_alertable(&it, PredictionLevel::Scores, now()));
    assert!(!is_prediction_play_alertable(&it, PredictionLevel::Key, now()));
    assert!(!is_prediction_play_alertable(&final_item(), PredictionLevel::Scores, now()));
}

#[test]
fn fantasy_events_need_a_credited_starter_and_the_level() {
    let it = item();
    let e = fantasy_event(&it, "pl_1", Side::Mine, FantasyLevel::Key, now()).unwrap();
    assert_eq!((e.kind, e.headline.as_str()), (FantasyEventKind::Score, "Touchdown"));
    assert!(fantasy_event(&it, "pl_1", Side::Opponent, FantasyLevel::Key, now()).is_some(), "key: both sides' scores");
    assert!(fantasy_event(&it, "pl_1", Side::Opponent, FantasyLevel::Mine, now()).is_none(), "mine: own Starters only");
    assert!(fantasy_event(&it, "pl_1", Side::Mine, FantasyLevel::Off, now()).is_none());

    let mut gain = item();
    gain.significance = Some(Significance::Notable);
    let e = fantasy_event(&gain, "pl_1", Side::Mine, FantasyLevel::Key, now()).unwrap();
    assert_eq!((e.kind, e.headline.as_str()), (FantasyEventKind::Big, "30 yards"));
    assert!(fantasy_event(&gain, "pl_1", Side::Opponent, FantasyLevel::Key, now()).is_none(), "an opponent's big play isn't news");
    gain.detail = Some(PlayDetail::Nfl(FootballPlay { yards: Some(24.0), ..FootballPlay::default() }));
    assert!(fantasy_event(&gain, "pl_1", Side::Mine, FantasyLevel::Key, now()).is_none());

    let mut pat = item();
    pat.players = vec![Player { id: "pl_k".into(), name: "Jake Elliott".into(), role: "kicker".into() }];
    pat.play_type = Some("Extra Point Good".into());
    assert!(fantasy_event(&pat, "pl_k", Side::Mine, FantasyLevel::Key, now()).is_none(), "extra points don't count");
    pat.play_type = Some("field goal good".into());
    assert!(fantasy_event(&pat, "pl_k", Side::Mine, FantasyLevel::Key, now()).is_some(), "field goals do (any case)");

    let mut tackler = item();
    tackler.players = vec![Player { id: "pl_1".into(), name: "Matt Milano".into(), role: "tackler".into() }];
    assert!(fantasy_event(&tackler, "pl_1", Side::Mine, FantasyLevel::Key, now()).is_none());

    let mut college = item();
    college.league = League::Cbb;
    college.players = vec![Player { id: "pl_1".into(), name: "Cooper Flagg".into(), role: "shooter".into() }];
    assert!(fantasy_event(&college, "pl_1", Side::Mine, FantasyLevel::Key, now()).is_none(), "college basketball credits nobody");
    college.league = League::Cfb;
    college.players = vec![Player { id: "pl_1".into(), name: "Arch Manning".into(), role: "passer".into() }];
    assert!(fantasy_event(&college, "pl_1", Side::Mine, FantasyLevel::Key, now()).is_some(), "college football reads as the NFL");
}

#[test]
fn a_basketball_milestone_is_the_only_nba_event() {
    let mut it = item();
    it.league = League::Nba;
    it.players = vec![Player { id: "pl_1".into(), name: "Jayson Tatum".into(), role: "shooter".into() }];
    let credit = |id: &str, credit: &str| Credit { id: id.into(), credit: credit.into() };
    it.detail = Some(PlayDetail::Nba(BasketballPlay {
        credits: vec![
            credit("pl_1", "fantasy:points-30"),
            credit("pl_1", "fantasy:double-double"),
            credit("pl_2", "fantasy:points-20"),
            credit("pl_1", "assist"),
        ],
        ..BasketballPlay::default()
    }));
    let e = fantasy_event(&it, "pl_1", Side::Opponent, FantasyLevel::Key, now()).unwrap();
    assert_eq!((e.kind, e.headline.as_str()), (FantasyEventKind::Milestone, "30 points · Double-double"));
    it.detail = Some(PlayDetail::Nba(BasketballPlay::default()));
    assert!(fantasy_event(&it, "pl_1", Side::Mine, FantasyLevel::Key, now()).is_none(), "a plain NBA bucket isn't a Fantasy event");
}

#[test]
fn headlines_name_the_play() {
    let mut it = item();
    assert_eq!(headline(&it), "Touchdown");
    it.play_type = Some("Interception Return Touchdown".into());
    assert_eq!(headline(&it), "Pick six");
    it.league = League::Mlb;
    it.play_type = Some("home_run".into());
    assert_eq!(headline(&it), "Home run");
    it.play_type = Some("hit_by_pitch".into());
    assert_eq!(headline(&it), "Run scores, hit by pitch");
    it.league = League::Nhl;
    it.detail = Some(PlayDetail::Nhl(HockeyPlay { strength: Some("power play".into()), ..HockeyPlay::default() }));
    assert_eq!(headline(&it), "Power-play goal");
    it.league = League::Nba;
    it.play_type = Some("Driving Dunk Shot".into());
    it.detail = Some(PlayDetail::Nba(BasketballPlay { points: Some(2.0), ..BasketballPlay::default() }));
    assert_eq!(headline(&it), "Dunk");
    it.play_type = Some("Free Throw - 1 of 2".into());
    assert_eq!(headline(&it), "Free throw");
    it.kind = ItemKind::Overturn;
    assert_eq!(headline(&it), "Overturned");
}

#[test]
fn nfl_descriptions_are_cleaned_as_the_web_cleans_them() {
    assert_eq!(
        clean("(Shotgun) (No Huddle) J.Hurts pass to A.Brown for 30 yards, TOUCHDOWN.", League::Nfl),
        "J.Hurts pass to A.Brown for 30 yards, TOUCHDOWN."
    );
    assert_eq!(
        clean("L.Johnson reported in as eligible.  J.Hurts pass to L.Johnson for 2 yards", League::Nfl),
        "J.Hurts pass to L.Johnson for 2 yards"
    );
    assert_eq!(
        clean("J.Elliott 45 yard field goal is GOOD, Center-C.Johnson, Holder-B.Mann.", League::Nfl),
        "J.Elliott 45 yard field goal is GOOD."
    );
    assert_eq!(clean("(Run formation) S.Barkley up the middle (D.Smith).", League::Nfl), "S.Barkley up the middle (D.Smith).");
    assert_eq!(clean("(12:31) S.Barkley left end", League::Nfl), "(12:31) S.Barkley left end", "only formation tags go");
    assert_eq!(clean("  (Shotgun) kept in the NBA  ", League::Nba), "(Shotgun) kept in the NBA");
}

#[test]
fn messages_name_the_source_and_why_then_the_play() {
    let it = item();
    let a = alert_message(&it, &Reason::Following);
    assert_eq!(a.title, "FOLLOWING · PHI touchdown");
    assert_eq!(a.body, "DAL 20–21 PHI · Q4 2:00 · J.Hurts pass short right to A.Brown for 30 yards, TOUCHDOWN.");
    assert_eq!(a.open, OpenTarget::Game { game_id: "gm_1".into(), play_id: Some("it_1".into()) });
    assert_eq!(a.tag, "gm_1");

    let a = alert_message(&it, &Reason::Prediction { id: "pr_1", prediction: "Eagles win: 62%" });
    assert_eq!(a.title, "PREDICTION · Eagles win: 62%");
    assert!(a.body.starts_with("Touchdown · DAL 20–21 PHI · Q4 2:00 · "), "{}", a.body);
    assert_eq!(a.open, OpenTarget::Prediction { prediction_id: "pr_1".into() });

    let ev = FantasyEvent { kind: FantasyEventKind::Score, headline: "Touchdown".into() };
    let r = Reason::Fantasy {
        side: Side::Opponent,
        player: "Brown",
        matchup: Some("Sunday Scaries 87.4–76"),
        league_id: "fl_1",
        event: Some(&ev),
    };
    let a = alert_message(&it, &r);
    assert_eq!(a.title, "FANTASY · Opp. Brown · Touchdown");
    assert!(a.body.ends_with("DAL 20–21 PHI · Sunday Scaries 87.4–76"), "{}", a.body);
    assert_eq!(a.open, OpenTarget::Matchup { league_id: "fl_1".into() });

    let a = alert_message(&final_item(), &Reason::Following);
    assert_eq!((a.title.as_str(), a.body.as_str(), a.final_), ("FOLLOWING · Final", "Final: PHI 21, DAL 20", true));
    assert_eq!(a.open, OpenTarget::Game { game_id: "gm_1".into(), play_id: None });
}

#[test]
fn one_alert_an_item_the_most_personal_source_first() {
    let all = levels(FollowingLevel::Scores, PredictionLevel::Scores, FantasyLevel::Key);
    let mut ctx = NotifyContext {
        followed_teams: HashSet::from(["tm_b".to_string()]),
        predictions: vec![PredictionRef { game_id: "gm_1".into(), id: "pr_1".into(), title: "Eagles win: 62%".into() }],
        starters: vec![starter("pl_qb", Side::Opponent), starter("pl_1", Side::Mine)],
        ..Default::default()
    };
    // The Viewer's own Starter wins over the opponent's, a Prediction and a Follow.
    let a = evaluate(&item(), &ctx, all, now()).unwrap();
    assert_eq!(a.title, "FANTASY · Your Brown · Touchdown");
    // No Starters: the Prediction.
    ctx.starters.clear();
    assert_eq!(evaluate(&item(), &ctx, all, now()).unwrap().open, OpenTarget::Prediction { prediction_id: "pr_1".into() });
    // At "key" a Prediction's plays don't alert: the Follow does.
    let key = levels(FollowingLevel::Scores, PredictionLevel::Key, FantasyLevel::Key);
    assert_eq!(evaluate(&item(), &ctx, key, now()).unwrap().title, "FOLLOWING · PHI touchdown");
    // A followed Player covers it too.
    ctx.followed_teams.clear();
    ctx.followed_players.insert("pl_qb".into());
    assert_eq!(evaluate(&item(), &ctx, key, now()).unwrap().title, "FOLLOWING · PHI touchdown");
    // Nothing covers it.
    ctx.followed_players.clear();
    assert!(evaluate(&item(), &ctx, key, now()).is_none());
}

#[test]
fn a_starter_at_a_level_that_skips_it_falls_through_to_other_sources() {
    let mine_only = levels(FollowingLevel::Scores, PredictionLevel::Key, FantasyLevel::Mine);
    let ctx = NotifyContext {
        followed_teams: HashSet::from(["tm_a".to_string()]),
        starters: vec![starter("pl_1", Side::Opponent)],
        ..Default::default()
    };
    assert_eq!(evaluate(&item(), &ctx, mine_only, now()).unwrap().title, "FOLLOWING · PHI touchdown");
}

#[test]
fn collect_never_repeats_an_item_and_caps_a_game() {
    let mut n = allowed();
    let ctx = NotifyContext { followed_teams: HashSet::from(["tm_b".to_string()]), ..Default::default() };
    let ev = vec![upsert(item())];
    assert_eq!(n.collect(&ev, &ctx, now()).len(), 1);
    assert!(n.collect(&ev, &ctx, now()).is_empty(), "a revision of the same item never alerts again");

    let plays: Vec<TimelineEvent> = (2..12)
        .map(|i| {
            let mut it = item();
            it.id = format!("it_{i}");
            upsert(it)
        })
        .collect();
    assert_eq!(n.collect(&plays, &ctx, now()).len(), ALERTS_PER_WINDOW - 1, "six a Game per 15 minutes");
    assert_eq!(n.collect(&[upsert(final_item())], &ctx, now()).len(), 1, "a Final always goes through");
    let mut later = item();
    later.id = "it_later".into();
    later.occurred_at = "2026-12-05T12:16:00Z".into();
    let t = epoch_ms("2026-12-05T12:16:00Z");
    assert_eq!(n.collect(&[upsert(later)], &ctx, t).len(), 1, "the window moves on");
}

#[test]
fn nothing_when_every_source_is_off_or_macos_said_no() {
    let ctx = NotifyContext { followed_teams: HashSet::from(["tm_b".to_string()]), ..Default::default() };
    let mut off = Notify { levels: Some(levels(FollowingLevel::Off, PredictionLevel::Off, FantasyLevel::Off)), ..allowed() };
    assert!(off.collect(&[upsert(item())], &ctx, now()).is_empty());
    let mut denied = Notify { permission: Permission::Denied, ..Default::default() };
    assert!(denied.collect(&[upsert(item())], &ctx, now()).is_empty());
    let mut unbundled = Notify { permission: Permission::Unavailable, ..Default::default() };
    assert!(unbundled.collect(&[upsert(item())], &ctx, now()).is_empty());
}

#[test]
fn the_first_alert_asks_and_holds_until_the_answer() {
    let ctx = NotifyContext { followed_teams: HashSet::from(["tm_b".to_string()]), ..Default::default() };
    let mut n = Notify::default();
    let alerts = n.collect(&[upsert(item())], &ctx, now());
    assert_eq!(alerts.len(), 1, "rules run before permission is known");
    assert_eq!(n.route(alerts), Route::Ask);
    assert_eq!(n.permission, Permission::Asking);
    let more = n.collect(&[upsert(final_item())], &ctx, now());
    assert_eq!(n.route(more), Route::Nothing, "asked once");
    let held = n.answered(Permission::Allowed);
    assert_eq!(held.len(), 2);
    assert!(n.pending.is_empty());
    let mut again = item();
    again.id = "it_again".into();
    let next = n.collect(&[upsert(again)], &ctx, now());
    assert!(matches!(n.route(next), Route::Post(a) if a.len() == 1));

    let mut no = Notify::default();
    let a = no.collect(&[upsert(item())], &ctx, now());
    no.route(a);
    assert!(no.answered(Permission::Denied).is_empty(), "nothing shows if they say no");
}

#[test]
fn click_targets_round_trip() {
    for t in [
        OpenTarget::Game { game_id: "gm_1".into(), play_id: Some("gm_1~p:9".into()) },
        OpenTarget::Game { game_id: "gm_1".into(), play_id: None },
        OpenTarget::Prediction { prediction_id: "pr_1".into() },
        OpenTarget::Matchup { league_id: "fl_1".into() },
    ] {
        assert_eq!(parse_target(&target_key(&t)), Some(t));
    }
    assert_eq!(parse_target("nonsense"), None);
}
