# Sportsline

A live, livestream-style timeline of play-by-play across the sports a viewer cares about, with filtering and drill-in to full game and play detail. This glossary defines the domain language; it is not a spec.

## Language

### Leagues & Sources

**League**:
One of the competitions Sportsline covers: MLB, NBA, NFL, NHL, college football (FBS) and men's college basketball (Division I). The college Leagues are covered by Opt-in: only the Games a Viewer opts into are read at all. Other leagues are out of scope.
Each Viewer arranges the Leagues: the order they appear in, and which are hidden. A hidden League is left out of All and the League row, but its Follows still count.
_Avoid_: sport (a sport can span several leagues)

**Source**:
An external provider of live game data for a League. Each League has exactly one Source at a time, and Source-specific shapes never leak past the boundary into the shared model.
_Avoid_: feed, API, provider

### Plays

**Play**:
The single unit that appears on the timeline, sized to each League's natural unit: a plate appearance or a game-relevant action during one, such as a stolen base, pickoff, wild pitch, balk, pitching change or substitution (MLB), a snap including penalties and timeouts (NFL), or a single game event such as a shot, foul, rebound, substitution or timeout (NBA, NHL). Drives, innings and possessions are groupings of Plays, never Plays themselves.
_Avoid_: event, action, update

**Involved Player**:
A player named in a Play (batter, pitcher, shooter, rebounder, passer, tackler, etc.). Merely being on the field or ice does not make a player involved.

**Significance**:
How much a Play matters, assigned per League: Scoring (changes the score; in the NBA, where baskets come constantly, only a go-ahead basket that gives a team the lead), Notable (momentum or game-state moments that don't score, such as turnovers, ejections, lead changes), or Routine (everything else).
_Avoid_: priority, importance, weight

**Retention**:
How long Plays are kept. Scoring and Notable Plays, Game Milestones and any Play with a Reaction are kept for good; Routine Plays are trimmed once their Sports Day is more than 30 days old. A Game's thread from before then shows only what mattered.
_Avoid_: archive, expiry, TTL

**Clutch**:
A close Game in its final stretch (e.g. last minutes of the 4th quarter or 3rd period, 9th inning onward), during which Routine Plays are promoted to Notable. Each League defines its own Clutch threshold.
_Avoid_: crunch time, late game

**Play Type**:
A League-specific category of Play (e.g. home run, strikeout, three-pointer, sack, power-play goal) that a Viewer can filter by.

**Pitch**:
A single pitch within an MLB plate appearance. Pitches are detail inside a Play, never Plays themselves.

**Revision**:
A Source's change to the facts of an existing Play (e.g. a hit rescored as an error, a two scored as a three). The Play keeps its place on the Timeline. It is marked only when its points, result, yards or who made it changed: Sources revise nearly every Play, mostly to add tacklers and assists or reword it.
_Avoid_: edit, correction

**Overturn**:
A Revision that undoes a scoring or game-changing outcome (e.g. a touchdown reversed on review, a goal disallowed after a challenge). Unlike a Revision, it surfaces as a new item at the top of the Timeline, while the original Play stays visible, struck through.
_Avoid_: reversal, reversed play

**Removal**:
A Source deleting a Play entirely (e.g. a duplicate or phantom entry). The Play disappears from the Timeline without trace.

### Games

**Team**:
A franchise in a League, identified by Sportsline's own identity. A relocated or renamed franchise is the same Team.
_Avoid_: club, franchise, squad

**Player**:
An athlete in a League, identified by Sportsline's own identity independent of any Source and of the Team they currently play for.
_Avoid_: athlete

**Game**:
A single scheduled contest between two Teams in a League. Plays always belong to exactly one Game.
_Avoid_: match, event, contest

**Situation**:
A live Game's current state between Plays: score, segment, clock or outs, and League-specific context (count and runners in MLB, down and distance in NFL, strength in NHL, possession in NBA). The Situation belongs to the Game and is never a Timeline item; Plays appear on the Timeline only once complete.
_Avoid_: game state, live state

**Game Milestone**:
A change in a Game's state, rather than an on-field action, that appears on the Timeline alongside Plays: start, end of a segment (inning, period, quarter, half), final, delay or suspension, and postponement.
_Avoid_: status update, game event

**Game Detail**:
The drill-in view of one Game: scoreboard, linescore, box score, and every Play grouped by the League's natural segment (drive, half-inning, period, quarter).

**Game Preview**:
What Game Detail shows of a Game that hasn't started: when, where and on what channel, the line, each side's chance to win, records and last five, leaders, and who's in doubt. ESPN's, for every League.

**Standings**:
Where every Team in a League stands: by conference (the American and National League in MLB), with a line where the playoffs would cut off if the season ended today, by division, and overall. A college League has its conferences and the AP Top 25. ESPN's, for every League.

**Game on Kalshi**:
Until a Game's over, Game Detail links to its page on Kalshi, with what each side of the winner, the main spread and the main total costs there now. The main one is the line priced nearest even.

**Play Detail**:
The drill-in view of one Play: its game-state context at that moment, League-specific specifics (Pitches, field position, shot location), and each Involved Player's in-game stats as of that Play.

### Interests

**Follow**:
A viewer's declared interest in a Team, Player or League. A Team Follow covers every Play in that Team's Games (both sides); a Player Follow covers only Plays where that player is an Involved Player; a League Follow covers every Play in that League.
_Avoid_: subscription, favorite, watch

**Timeline**:
The live, reverse-chronological stream of Plays and Game Milestones in the Viewer's chosen Scope on one Sports Day, deduplicated, then narrowed by any active filters (one Game, Highlights).
_Avoid_: feed, stream, ticker

**Scope**:
Which Plays a Timeline draws from: All (every League the Viewer hasn't hidden), Following (the Viewer's Follows), Predictions (the Games their open Predictions depend on, or just one Prediction's: its Players' plays and its other Legs' Games), Fantasy (plays by both sides' Starters in their Matchups), or a single League (for a college League, only the Games the Viewer opted into). A Viewer switches Scope from the main navigation, whose three tabs are Games, Predictions and Fantasy, from any screen, or by swiping across the Timeline in the same order. Following isn't a tab but a filter on Games: that tab stands for All, Following and every single League, chosen on the row in its hero, and returns to the last of those the Viewer chose. (The Mac app still has Following as a tab of its own.) Within a Scope the Timeline can be narrowed to one of its Games, open Predictions or Matchups: from the Home board over the feed, at every width. On a phone or tablet tapping a Game, Prediction or Matchup narrows to it, tapping it again opens it in full, and a strip over the narrowed feed opens it or shows everything again; on a wide screen one click narrows to it and opens it in the pane beside the feed, and clicking it again closes both. A Scope with nothing behind it yet (no Follows, no Kalshi connection, no Fantasy connection or Matchup) still shows when chosen, with a prompt to set it up instead of plays. The Timeline opens on the Scope last chosen on the device; otherwise on All.
_Avoid_: view, mode (the nav's "tabs" are Scopes; say Scope)

**Team page**:
Everything about one Team: its season from the Source (what's next, and results, each opening that Game's thread; an older Game is fetched when opened), its record from those results, and its roster (each opening the Player). Opened from a Team's avatar anywhere.
_Avoid_: team profile, team hub

**Opt-in**:
How a college Game comes to be read at all: there are far too many college Games to store or follow every one, so one is stored only when some Viewer follows one of its teams, a Prediction is matched to it, or it's opened from its Team page, and followed live only while one of those still holds (an open Prediction, a Follow, the opened Game). With nothing opted into, the Source isn't asked. Each college League's team list is kept, so any team can be followed. A Viewer's All, and each college League's own Scope, show only the college Games they opted into; a college League can't be followed whole.
_Avoid_: subscribe, track (say opt into)

**Conference**:
One of college football's major conferences: the SEC, Big Ten, Big 12 and ACC. Like a Ranked team's rank, a team's Conference is recorded per Game and shown beside it; it isn't a Scope or a Follow.
_Avoid_: division, league (a Conference is within the college football League)

**Ranked**:
A college team in the AP Top 25 when a Game is played. The rank belongs to the Game, not the Team: it is the team's rank that week, shown beside its name.
_Avoid_: top team, rated

**Stakes**:
What a Viewer has riding on the night: their Fantasy Matchups' Starters (and their opponents'), the Players and Games in their open Predictions, and their Follows. Each Play is tagged with the Stakes it moved ("★ Your starter · Brunson", a Leg's count so far), and Games' feed can show **All** of its Plays or only **Mine**: those that move the Viewer's own. Predictions and Fantasy have no such choice: everything there is theirs.
_Avoid_: bets, exposure

**Feed** and **Need**:
Games' two views, under the Home board. Feed is the Plays, with All or Mine at the end of its row. Need is what the Viewer still needs, a block for each live Game: the Legs still to be decided, each with what's left ("6 more", "181 left", "Up 3"); in a category league, the count that would take a category; and what each side's Starters have in it. A Leg leaves once it's hit or can't be, and a Combo with a Leg lost needs nothing at all. With nothing at stake live, it says so and lists what's next. Both keep to the filter chosen on Games. The first visit opens on Feed; after that, on the one last chosen on the device. A Viewer with no Stakes is offered neither. A Game with something at stake has the same two on its own page (Need, Plays), where Need has every Leg and Starter.
_Avoid_: I need, Affects me, Everything (their old names). In code and the API, Need is the **Outlook**.

**Conflict**:
One Player the Viewer needs opposite things of: a Leg needs more of a stat while their opponent starts them, or less of it while the Viewer does. Marked in Need; the mark opens both sides.
_Avoid_: hedge, clash

**Home board**:
Over the feed at every width (on a wide screen, over the feed's column, beside the pane), and the one place the Viewer picks what the Timeline shows. Every tab opens on the same shape: its hero (one card in the tab's own color with its headline: live Games, the portfolio's worth, the Matchup's score; under Games, its filters in it), then what the tab can be narrowed to (its Games, or under Predictions the open Predictions, under Fantasy the Matchups) as a grid or collapsed to one row, the Viewer's choice on the device. Once it scrolls away, the tab's headline and its scores stay pinned under the header. The main navigation's tabs (the tab bar, or the rail) stay the only way between tabs.
_Avoid_: dashboard, scoreboard

**Highlights**:
A Timeline filter that keeps only Scoring and Notable Plays (and Game Milestones).
_Avoid_: top plays, key plays

**Sports Day**:
The calendar day a Game belongs to for display, rolling over at 6am Eastern so late West Coast Games count toward the evening they started. The Timeline opens on today's Sports Day.
_Avoid_: date, game day

**Read Marker**:
A Viewer's position on the Timeline when they last stopped reading, shown as a "you were here" divider when they return.
_Avoid_: bookmark, last seen

**Catch-up**:
What happened while the Viewer was away, offered at the top of the Timeline when they return past their Read Marker: the Finals and the key Plays since then. Dismissing it does not move the Read Marker.
_Avoid_: recap, digest, summary

**Last night**:
What the Sports Day before today came to for one Viewer: the Predictions it settled, where it left each Matchup, and the Plays that decided them. Its card is on Games in the morning, until it's dismissed or the day's first Game (noon Eastern if that's earlier); Settings always opens it. A Prediction belongs to the night of the last of its Games to have begun when it settled, one sold early to the night it was sold.
_Avoid_: recap, daily digest, summary (Catch-up is what happened since the Viewer last looked)

**Reaction**:
A Viewer's one-emoji response to a Play. Each Viewer has at most one Reaction per Play; reacting again replaces it.
_Avoid_: like, emote

**Prediction**:
A Viewer's position on a Kalshi market, read from their connected Kalshi account: a single Prediction (one market, e.g. "CLE to win", "Taylor 70+ receiving yards") or a Combo. Open until Kalshi settles it, then kept with its result and profit or loss.
_Avoid_: bet, wager, position (Kalshi's word, not ours)

**Combo**:
A Prediction made of several Legs that wins only if every Leg does, like a parlay. Its Legs can span Games and Leagues.
_Avoid_: parlay, multi

**Leg**:
One market a Prediction rests on, with the side taken (yes or no), and the Game, Team or Player it's about once matched to ours. A single Prediction has one Leg. A Leg is pending, won or lost.
_Avoid_: pick, selection

**Odds**:
The market's current chance of a Leg or Prediction resolving yes, from Kalshi's prices, shown as a percentage alongside where the Viewer got in. They move as the Game is played. A Combo's Odds are its Legs' Odds multiplied (a won Leg counting as certain), which is also what its cash-out is worth.
_Avoid_: line, price (the dollar figure behind it)

**Record**:
A Viewer's Predictions over a range (7 days, 30 days, a custom range or all time), by when each was made: the volume staked, how they've done (settled results only), and where they win and lose by sport, market, Combo size and Leg.
_Avoid_: stats, history (the list of Predictions), performance

**Sharp pick**:
One of the day's five Kalshi offers priced furthest below its Fair price, after Kalshi's fee, across NFL, NBA, MLB and NHL winners and main-line spreads and totals, that the Teams' Form doesn't argue against; with one combo of two or three likely legs from different Games. Published each morning for every Viewer, then followed to its Closing line value and result. Not a Prediction: nobody has bet it until a Viewer does.
_Avoid_: tip, lock, best bet

**Fair price**:
The chance a market resolves yes according to the sharp sportsbooks and exchanges (Pinnacle first), with their margins taken out and weighted toward the sharpest.
_Avoid_: true odds, consensus line

**Edge**:
A Sharp pick's Fair price minus what it costs on Kalshi, price plus fee, in percentage points. Graded strong (3 or more), edge (1 to 3) or thin (less: the best of a fairly priced day).
_Avoid_: value, EV (expected value per dollar is the Edge divided by the cost)

**Form**:
How a Team has played lately: its record and average margin over the last week, or its last three Games when that's fewer (an NFL week). It backs a Sharp pick when the Team it's on has been outplaying the other (or, for a total, when their recent games ran over or under the line), and leaves out a pick it clearly argues against.
_Avoid_: trend, streak, momentum

**Closing line value**:
How far Kalshi's price moved toward a Sharp pick by the time its Game started, in percentage points. Picks that keep beating the close are sharp, whatever a handful of results say.
_Avoid_: CLV in the app's text, line movement

**Progress**:
Where a stat Leg stands against its line while the Game is played: the count so far from the live box score (a team's or Player's receiving yards, a Player's points) or the score itself (totals), against what it takes to win ("212 of 300").
_Avoid_: tracker, status

**Cash out**:
A Viewer selling an open Prediction back on Kalshi from its sheet, all of it or some contracts, held to confirm. A single sells into its market at the price shown, or up to 2¢ under it, whatever fills at once; a Combo has no order book, so Sportsline asks Kalshi's market makers for a quote and sells at the price the Viewer accepts. It only ever sells what the Viewer holds, with their trade key (docs/adr/0012). Beside it, Open in Kalshi takes them to the market there (a Combo to their portfolio).
_Avoid_: sell, close, exit (say cash out)

**Winning image**:
A Prediction that made money, won or cashed out, as a picture to share from its sheet, as a post or a story: the profit after fees, what went in and came back, and each Leg with what it came to, or the same with no money on it. Offered only when the profit is certain and none of it is left: settled with every Leg won, or all of it sold, whatever its Legs do next, or part of it sold and the rest settled. One cashed out says so ("Cashed out", "Partly cashed out") and has where each Leg stood, never that it won. The server says where each thing goes; the Viewer's own device draws it, so no address ever holds it (docs/adr/0020).
_Avoid_: card, slip, receipt

**Fantasy league**:
A Viewer's fantasy league: on ESPN (football, basketball or baseball), read through their ESPN connection, or on Sleeper (football), read through their Sleeper connection. The Viewer's own Fantasy team in it, and this scoring period's Matchup; both providers' leagues look and behave the same.
_Avoid_: league (that's a sports League), contest

**Fantasy team**:
A team in a Fantasy league: its manager, and its Lineup of real Players.
_Avoid_: squad, roster (a Lineup is the roster as set)

**Lineup**:
A Fantasy team's Players as set for the scoring period, each in a slot: Starters, whose stats count, and the bench.
_Avoid_: roster, depth chart

**Matchup**:
The Viewer's Fantasy team against its opponent this scoring period, decided by fantasy points (or categories), live while their Starters play.
_Avoid_: game (a Game is real), fixture

**League Matchups**:
The other Matchups in a Viewer’s Fantasy league this scoring period, between teams that aren’t the Viewer’s: their scores kept with each sync and shown under the Timeline’s Fantasy cards while the Viewer’s Matchup in that league is selected (on a phone, which has no cards, listed in the Matchup’s sheet instead), and with it on the league’s page, each opening in full (both Lineups) when tapped. Read only to look at: they add nothing to the Fantasy feed or Alerts.
_Avoid_: scoreboard, other games

**Standings**:
Every Fantasy team in a Viewer’s Fantasy league first to last: its record, Fantasy points for and against (points leagues only) and streak, with how many make the playoffs. Kept with each sync, read from the same league data as the Matchup; ESPN’s own order, Sleeper’s placed by record, then points for. Shown on the league’s page.
_Avoid_: table, rankings

**League history**:
A Viewer’s Fantasy league across every season its provider keeps: who won each season (from the playoff bracket’s final), each manager’s all-time record (regular season, playoff appearances and record, titles and lost finals), the Viewer’s head-to-head against every manager they’ve played, and in points seasons the league’s records (highest and lowest score, biggest and closest win). Managers, not teams, carry it across seasons, and co-managers each share their team’s results; consolation games count toward none of it. The seasons are the ones the provider names (ESPN lists a league’s earlier seasons; Sleeper links each season’s league to the one before). A complete season is read once and kept, the one being played at most hourly. Shown on the league’s page.
_Avoid_: archive, past seasons (say League history)

**Scoring leaders**:
A Viewer’s Fantasy league’s best this scoring period, read with each sync from every team’s Lineup: in a points league its top Players by Fantasy points, overall or at each position (a bench Player counts, marked), and every team’s score this Matchup; in a category league each Category’s top ten, today or over the whole Matchup, and on ESPN every Fantasy team ranked in it by its own total: a rate (FG%, ERA) ranks only Players with the volume behind it, lowest first where lower wins, and a count where lower wins (turnovers) ranks most first, as who’s costing their side. Shown on the league’s page.
_Avoid_: leaderboard, top performers

**Available players**:
The Players no Fantasy team in a Viewer’s Fantasy league has, searched by name or Team and narrowed by position, each with their stats and opening their Player page: on ESPN its 300 most rostered free agents and waiver Players, with their season or last 15 days in the league’s Categories (per game in basketball) or Fantasy points, the share of ESPN’s leagues that roster them and how that moved this week; on Sleeper everyone projected this week, most projected first, with their season’s Fantasy points (Sleeper doesn’t say who’s on waivers). Read from the provider while the Viewer looks at the league’s page, never stored. In an ESPN league with Roster moves on, each is a Roster move away.
_Avoid_: free agents (ESPN’s word, and it leaves out waivers), waiver wire

**Rostered**:
On a Fantasy team in one of the Viewer’s Fantasy leagues: starting, benched, on injured reserve or a taxi squad. A league’s Players tab shows everyone, a rostered Player as “Rostered · team”, or “Yours · team” for the Viewer’s own, and only an Available one can be added; Available alone is one choice away. A Player’s page names every one of the Viewer’s leagues where a team has them, and any that couldn’t be checked. Always the Fantasy team, never the Player’s real Team.
_Avoid_: owned, taken

**Big night**:
An Available player doing far more tonight than in a normal full game of theirs (football: than projected for the week), as measured on past seasons to be worth picking up; football and basketball only. Shown as a card on the Fantasy tab, in the first of the Viewer’s ESPN leagues where ESPN says the Player is available and Roster moves are on: what they’ve done over their normal, and a Roster move away. One a Player a night, three at most, until noon Eastern the next day; dismissed, that Player stays away from that league for a week. Never an Alert (docs/adr/0021).
_Avoid_: hot pickup, breakout

**Lineup change**:
A Viewer moving their own Players between starting places, the bench and IR in an ESPN league, for today or a later day, under the same opt-in as Roster moves (docs/adr/0010). All of it is made or none; a Player whose Game has started, by ESPN's word, can't be moved. Not on Sleeper.

**Lineup guard**:
The check that finds a Viewer’s own Starters who are out with a Game still to come, who on their bench can take each one’s place, and the time it’s too late. Said once in an Alert that opens Quick lineup filled in, and on the league in the Fantasy tab. Head-to-head leagues only; on Sleeper, or with Roster moves off, it can’t be set from here (docs/adr/0019).
_Avoid_: injury alert, auto-sub (nothing is changed)

**Roster move**:
A change a Viewer makes to their own Fantasy team in an ESPN league from Sportsline: adding a free agent, claiming a Player on waivers (with a bid where the league has a budget) or dropping a Player, any of them with a drop. Off until the Viewer turns roster moves on for their ESPN connection, and made only when they confirm one; sent to ESPN once, then done, pending (a claim before waivers run), lost, refused with ESPN’s reason, or unknown until the league’s next syncs settle it (docs/adr/0010). Not on Sleeper, which has no way to make one.
_Avoid_: transaction (ESPN’s word, which takes in trades), pickup

**Injury Event**:
A notable Player on another team in a Viewer’s Fantasy league turning doubtful, out or injured, seen between two of the league’s rosters (kept about hourly). Notable: rostered in 80% of ESPN’s leagues, or a Starter where ownership isn’t known (Sleeper).
_Avoid_: injury alert (an Alert is a push)

**Who Has?**:
A guessing game made from an Injury Event, in the leagues the Viewer opts into (each off until they turn it on from the league’s page): the next time the Viewer opens the app it pops up once, asking which of four teams in the league has the Player. Answered or passed on, it never comes back; offered for two days. The Viewer’s record of right guesses is kept.
_Avoid_: quiz, trivia

**League activity**:
A Viewer’s Fantasy league’s recent moves, newest first: adds, drops, waiver claims (with a winning bid, where the league bids, and every other team’s claim on the same Player) and trades (each team’s haul together), each by the team that made it. Read from the provider while the Viewer looks at the league’s page, never stored; Sleeper’s this week and last.
_Avoid_: transactions (that’s the providers’ word), moves log

**What-if standings**:
A football points league’s standings had every team started its best lineup each finished week, against its opponents’ real scores: each team’s what-if record beside its real one, the points its best lineups would have added, and the losses a best lineup would have won (and whether one swap would have). Each week is read from the provider once it’s final, and kept.
_Avoid_: optimal standings, power rankings

**Fantasy points**:
What a Player's real stats are worth under a Fantasy league's scoring, totalled over a Lineup's Starters.
_Avoid_: score (a Game's), FP

**Category**:
One stat a head-to-head category league plays (runs, ERA, FG%, turnovers): each Matchup side's total over the matchup period, the better total leading it (lower for ERA, WHIP, turnovers). A side's Matchup score is the Categories it leads. Rates are totalled from their parts, never added.
_Avoid_: cat, stat category

**ESPN connection**:
A Viewer's link to their ESPN fantasy leagues, through their ESPN session cookies (docs/adr/0004). Read-only by Sportsline's choice, not ESPN's, except for the Roster moves and Lineup changes a Viewer turns on and makes (docs/adr/0010).
_Avoid_: login, integration

**Sleeper connection**:
A Viewer's Sleeper username, which finds their NFL leagues this season. Sleeper's leagues are public, so nothing secret is held.
_Avoid_: Sleeper login, Sleeper account (the Viewer has no password with us)

**Kalshi connection**:
A Viewer's link to their own Kalshi account, through a read-only API key they provide (docs/adr/0003). It lets Sportsline read their Predictions, never trade.
_Avoid_: login, integration

**Alert**:
A push notification to a Viewer's device, its title naming its source (Following, Prediction or Fantasy) and why it matters. Following: a Scoring Play, an Overturn of a score, or a Final in a Game their Team or Player Follows cover; NBA lead changes interrupt only in the fourth quarter or overtime while the margin is five points or less. Prediction: its key moments, meaning the odds on their side swinging sharply, a Combo's Leg hitting or missing, and its result; the same NBA limit applies when its Alert level adds scores. Fantasy: a Starter's key events, meaning their scores and, for the Viewer's own Starters, big plays; NBA Starters Alert on 20, 30 and 40 points, 10 rebounds, 10 assists, 5 steals, 4 blocks, and their first double-double or triple-double rather than every go-ahead basket. Each source sends at the Viewer's Alert level for it. League Follows never Alert. Never sent for history a LiveGame backfills.
_Avoid_: notification, push, ping

**Alert level**:
How much one Alert source sends a Viewer. Following: scores and finals, finals only, or off. Predictions: key moments, key moments plus every score in its Games, or off. Fantasy: key events for both sides' Starters, for the Viewer's own only, or off.
_Avoid_: notification settings, preferences

**Live Activity**:
The one card Sportsline keeps on a Viewer's iPhone Lock Screen while Games that matter to them are on: those with an open Prediction of theirs, a Starter of their own, or a Team they follow. It comes and goes by itself. An Alert about a Game on it lights the card instead of arriving as a notification, never both; without a card, Alerts arrive as they always have.
_Avoid_: widget, banner, live notification

**Viewer**:
A person signed in to Sportsline, who owns a set of Follows. Sportsline is only for Viewers: a signed-out visitor sees the landing page and nothing else.
_Avoid_: user, account, member

**Agent**:
An AI assistant (Grok, Claude, a Viewer's own bot) that uses Sportsline on a Viewer's behalf through its MCP server, with an API token the Viewer created (docs/adr/0007). It reads Sharp picks and their record and, if its token allows trading, makes Trade proposals; it never trades on its own.
_Avoid_: bot, integration, app

**API token**:
The secret a Viewer gives an Agent, shown once when made and revocable any time. It acts as that Viewer within its scope: read, or read and propose trades.
_Avoid_: API key (that's Kalshi's), password

**Trade proposal**:
A Kalshi order an Agent asks a Viewer to make: buy or sell so many contracts of one side of a market, at a limit price. The Viewer is sent an Alert and approves or rejects it on the Agents page within 10 minutes; only an approved one, within their limits, is sent to Kalshi (docs/adr/0008).
_Avoid_: trade, order (until it's placed), bet

**Trade key**:
A Viewer's second Kalshi key, used only to place the Trade proposals they approve: it can trade but never withdraw or transfer money. Separate from their Kalshi connection, which stays read-only.
_Avoid_: trading account, write key

**Trend pick**:
A Kalshi offer an Agent asks for on demand ("a good bet on the Avs game"), priced against Sportsline's own trends rather than the sharp books: each Team's recent margins and totals, shrunk toward average and blended with Kalshi's price (docs/adr/0009). Covers college football as well as the four Leagues Sharp picks cover. An ask can narrow to one Slate, or ask for a combo of 2–6 legs from different Games. Weaker than a Sharp pick, and labelled so.
_Avoid_: sharp pick (it isn't one), lock, tip

**Slate**:
A day's Games by kickoff window, Eastern: early (before 11am), noon (to 2:30pm), afternoon (to 6pm), evening (to 9:30pm) and late. Named for college football Saturdays ("the noon slate"), but any League's Games fall into one.
_Avoid_: window, time slot

**Price display**:
How a Viewer reads Kalshi prices, everywhere Sportsline shows one (Sharp picks, the Agents page, Alerts) and in what their Agents are told: cents (54¢, what a contract costs) or a payout multiplier (1.79x, what $1 pays back if it wins, after Kalshi's fee). Chances, edges and win rates stay percentages.
_Avoid_: odds format (Kalshi has no odds), decimal odds (those leave out the fee)
