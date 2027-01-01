//! Connecting, stopped at each of its states with made-up accounts: for screenshots and the tests, on the demo.

use rune::{TextEdit, Tx};

use super::{Account, Connection, Connections, FoundLeague, Known, Profile, Standing, Step};
use crate::app::{Load, State};

/// Every state an account's screen has.
pub const ALL: [&str; 31] = [
    "kalshi/start",
    "kalshi/again",
    "kalshi/failed",
    "kalshi/opening",
    "kalshi/trying",
    "kalshi/key",
    "kalshi/key-copied",
    "kalshi/key-wrong",
    "kalshi/done",
    "kalshi/on",
    "kalshi/leaving",
    "kalshi/trouble",
    "kalshi/web",
    "kalshi/offline",
    "espn/start",
    "espn/again",
    "espn/failed",
    "espn/trying",
    "espn/done",
    "espn/none",
    "espn/no-profile",
    "espn/unread",
    "espn/link-wrong",
    "espn/adding",
    "espn/on-none",
    "espn/on",
    "espn/leaving",
    "sleeper/start",
    "sleeper/wrong",
    "sleeper/done",
    "sleeper/on",
];

fn league(id: &str, provider: &str, sport: &str, name: &str) -> FoundLeague {
    FoundLeague { id: id.into(), provider: provider.into(), sport: sport.into(), name: name.into(), team_name: None, enabled: true }
}

/// Someone new: nothing connected, on a server that can.
fn nobody() -> Connections {
    Connections { kalshi_ways: vec!["sign-in".into(), "key".into()], adds_leagues: true, reconnects: true, ..Connections::default() }
}

fn new_person(s: &mut State) {
    s.phone.accounts.known = Known::Yes(nobody());
    s.phone.accounts.asked = Some(std::time::Instant::now());
    if let Load::Ready((p, _)) = &mut s.preds {
        (p.linked, p.connection) = (false, None);
        p.predictions.clear();
    }
    if let Load::Ready(f) = &mut s.fantasy {
        (f.linked, f.espn, f.sleeper) = (false, None, None);
        f.leagues.clear();
    }
}

/// A tab as a new person finds it: `predictions`, `fantasy`, either with `/web` (a server that can't connect it yet) or `/lapsed`.
pub fn tab(s: &mut State, what: &str) {
    let (tab, how) = what.split_once('/').unwrap_or((what, ""));
    s.load_predictions();
    s.load_fantasy();
    s.select_scope(tab);
    if how == "lapsed" {
        let over = || Some(Connection { state: Standing::Reconnect, ..Connection::default() });
        s.phone.accounts.known = Known::Yes(Connections { kalshi: over(), espn: over(), ..nobody() });
        s.phone.accounts.asked = Some(std::time::Instant::now());
        if let Load::Ready((p, _)) = &mut s.preds
            && let Some(c) = &mut p.connection
        {
            c.status = "error".into();
        }
        if let Load::Ready(f) = &mut s.fantasy
            && let Some(c) = &mut f.espn
        {
            c.status = "error".into();
        }
        return;
    }
    new_person(s);
    s.setup = Some(tab.into());
    if how == "web" {
        s.phone.accounts.known = Known::Web;
    }
}

/// `espn/sheet` goes on to ESPN's own page.
pub fn account(s: &mut State, what: &str, tx: &mut Tx) {
    let (a, how) = what.split_once('/').unwrap_or((what, "start"));
    let Some(a) = Account::ALL.into_iter().find(|x| x.slug() == a) else { return };
    new_person(s);
    super::open(s, a, tx);
    s.phone.accounts.asked = Some(std::time::Instant::now());
    let mut now = nobody();
    let state = match how {
        "again" => Standing::Reconnect,
        "trouble" => Standing::Trouble,
        _ => Standing::Ok,
    };
    let profile = (a == Account::Espn).then_some(match how {
        "no-profile" | "on-none" => Profile::None,
        "unread" => Profile::Unread,
        _ => Profile::Read,
    });
    let on = Connection { state, username: (a == Account::Sleeper).then(|| "sampleuser".into()), profile, ..Connection::default() };
    let none = matches!(how, "none" | "no-profile" | "unread" | "link-wrong" | "adding" | "on-none");
    if none || matches!(how, "again" | "trouble" | "done" | "on" | "leaving") {
        match a {
            Account::Kalshi => now.kalshi = Some(on),
            Account::Espn => now.espn = Some(on),
            Account::Sleeper => now.sleeper = Some(on),
        }
        if a != Account::Kalshi && !none {
            now.leagues = vec![
                league("fl_a", a.slug(), "football", "Sunday Scaries"),
                league("fl_b", a.slug(), "basketball", "The Office League of Extraordinary Gentlemen"),
                league("fl_c", a.slug(), "football", "Old College Friends"),
            ];
        }
    }
    let l = &mut s.phone.accounts;
    l.known = Known::Yes(now);
    l.step = match how {
        "opening" => Step::Opening,
        "trying" => Step::Trying,
        "key" | "key-copied" | "key-wrong" => Step::Key,
        "on-none" => Step::Start,
        _ if none || how == "done" => Step::Done,
        "leaving" => Step::Leaving,
        _ => Step::Start,
    };
    match how {
        "key" | "key-copied" | "key-wrong" => {
            l.public_key = Some("-----BEGIN PUBLIC KEY-----\nmade up\n-----END PUBLIC KEY-----".into());
            l.copied = how != "key";
            if how == "key-wrong" {
                l.key_id = TextEdit::new("0a1b2c3d-made-up");
                l.why = Some("Kalshi doesn’t know that key. Check the Key ID, and that you saved the key.".into());
            }
        }
        "failed" => {
            l.other_way = true;
            l.why = Some(match a {
                Account::Espn => "ESPN didn’t accept that sign-in. Sign in again.".into(),
                _ => "Kalshi’s sign-in didn’t finish. Try again.".into(),
            });
        }
        "link-wrong" => {
            l.link.url = TextEdit::new("https://fantasy.espn.com/football/league/join?leagueId=1&inviteId=made-up");
            l.link.why = Some(
                "ESPN won’t show that league to the account you connected. If you’re in it, you’re signed in to a different ESPN account."
                    .into(),
            );
        }
        "adding" => l.link.adding = true,
        "wrong" => {
            l.username = TextEdit::new("nobody-by-this-name");
            l.why = Some("Sleeper has no user by that name. Check the spelling.".into());
        }
        "web" => l.known = Known::Web,
        "offline" => l.known = Known::Failed("Couldn’t reach Sportsline. Check your connection.".into()),
        _ => {}
    }
    if how == "sheet" {
        super::begin(s);
    }
}

/// What tapping through it does, for a simulator with nobody to tap.
pub fn connect(s: &mut State, what: &str, tx: &mut Tx) {
    let (a, typed) = what.split_once('/').unwrap_or((what, ""));
    let Some(a) = Account::ALL.into_iter().find(|x| x.slug() == a) else { return };
    super::connect(s, a, tx);
    if a == Account::Sleeper && !typed.is_empty() {
        s.phone.accounts.username = TextEdit::new(typed);
        super::finish_sleeper(s);
    }
    if a == Account::Kalshi && typed == "page" {
        super::use_key(s);
        s.phone.accounts.begin = false;
        super::open_key_page(s);
    }
}
