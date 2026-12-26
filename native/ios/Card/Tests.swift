// The live card's reading and layout, run on this Mac by ios/test-card.sh. The samples are the ones the server tests too.

import Foundation

var failed = 0
func check(_ ok: Bool, _ what: String) { if !ok { failed += 1; print("FAIL  \(what)") } }

@main
struct Tests {
  static func main() throws {
    let dir = URL(fileURLWithPath: CommandLine.arguments[1])
    var all: [String: CardState] = [:]
    for f in try FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil) where f.pathExtension == "json" {
      let data = try Data(contentsOf: f), name = f.deletingPathExtension().lastPathComponent
      let s = try JSONDecoder().decode(CardState.self, from: data)
      all[name] = s
      // iOS keeps the state by encoding it again.
      check(try JSONDecoder().decode(CardState.self, from: JSONEncoder().encode(s)) == s, "\(name) comes back as it was")
      if name != "odd" { whole(name, s, data) }
    }
    check(all.count == 25, "every sample was read: \(all.count)")
    odd(all["odd"]!)
    nothing()
    layout(all)
    small()
    print(failed == 0 ? "The live card: \(all.count) samples, all checks pass." : "\(failed) failed")
    exit(failed == 0 ? 0 : 1)
  }

  /// Nothing the server sends is left out.
  static func whole(_ name: String, _ s: CardState, _ data: Data) {
    let raw = try! JSONSerialization.jsonObject(with: data) as! [String: Any]
    check(s.games.count == (raw["games"] as! [Any]).count, "\(name): games")
    check(s.stakes.count == (raw["stakes"] as! [Any]).count, "\(name): stakes")
    check(s.more == raw["more"] as! Int && s.at == raw["at"] as? Double, "\(name): more, at")
    for (k, r) in zip(s.stakes, raw["stakes"] as! [[String: Any]]) {
      check(k.legs.count == (r["legs"] as? [Any])?.count ?? 0 && k.starters.count == (r["starters"] as? [Any])?.count ?? 0 && k.moreLegs == r["moreLegs"] as? Int ?? 0, "\(name): legs, starters")
      for (l, w) in zip(k.legs, r["legs"] as? [[String: Any]] ?? []) { check(l.now == w["now"] as? Int && l.target == w["target"] as? Int && l.chance == w["chance"] as? Int && l.state == w["state"] as? String, "\(name): \(l.name)") }
    }
    check((s.line == nil) == (raw["line"] is NSNull), "\(name): line")
    for (g, r) in zip(s.games, raw["games"] as! [[String: Any]]) {
      let home = r["home"] as! [String: Any]
      check(g.id == r["id"] as! String && g.period == r["period"] as? String && g.clock == r["clock"] as? String, "\(name): \(g.id)")
      check(g.home.score == home["score"] as? Int && g.home.logo == home["logo"] as? String && g.home.color == home["color"] as? String, "\(name): \(g.id)'s home side")
    }
  }

  /// Unknown and broken values cost only themselves.
  static func odd(_ s: CardState) {
    check(s.games.map(\.id) == ["gm_1", "gm_3"], "odd: the good games stay: \(s.games.map(\.id))")
    check(s.games[0].clock == nil && s.games[0].away.score == 27 && !s.games[0].live, "odd: a wrong clock is no clock, an unknown state isn't live")
    check(s.stakes.count == 2 && s.stakes[0].value == "81%", "odd: stakes")
    check(s.line?.text == "Josh Allen 12 yard run" && s.more == 0, "odd: line")
  }

  static func nothing() {
    for t in ["{}", #"{"games":null,"line":3,"stakes":{},"at":"x"}"#, #"{"games":[{"away":{},"home":{"score":1e300}}],"more":-4}"#] {
      let s = try? JSONDecoder().decode(CardState.self, from: Data(t.utf8))
      check(s != nil && s!.more == 0, "reads \(t)")
      _ = CardLayout.fit(s ?? CardState(), room: CardLayout.Size.lock, hero: CardLayout.Size.hero, scale: 1)
    }
  }

  static func layout(_ all: [String: CardState]) {
    func lock(_ s: CardState, _ k: Double = 1) -> CardLayout { CardLayout.fit(s, room: CardLayout.Size.lock, hero: CardLayout.Size.hero, scale: k) }
    func island(_ s: CardState, _ k: Double = 1) -> CardLayout { CardLayout.fit(s, room: CardLayout.Size.island, hero: 0, scale: k) }
    for (name, s) in all {
      let rest = max(0, s.games.count - 1) + s.more
      let own = s.riding.contains { $0.kind == "fantasy" }, bet = s.riding.first { $0.kind != "fantasy" }
      for k in [1, 1.1, 1.2, 1.32] {
        let l = lock(s, k), i = island(s, k)
        check(l.height(k, hero: CardLayout.Size.hero) <= CardLayout.Size.lock, "\(name) at \(k) fits the Lock Screen: \(l)")
        check(i.height(k, hero: 0) <= CardLayout.Size.island, "\(name) at \(k) fits the island: \(i)")
        for f in [l, i] {
          check(!(s.line?.moment ?? false) || f.line > 0, "\(name) at \(k): the moment is always there")
          check(!own || f.matchup, "\(name) at \(k): the Matchup is always there")
          check(f.games == 0 || f.others + f.more == rest, "\(name) at \(k): every other game is shown or counted")
          if let bet, f.legs > 0 {
            let (legs, more) = bet.shown(rows: f.legs)
            check(legs.count + more == bet.legs.count + bet.moreLegs, "\(name) at \(k): every Leg is shown or counted")
          }
        }
        check(bet == nil || l.legs > 0 || l.prediction, "\(name) at \(k): the Prediction is on the Lock Screen: \(l)")
      }
      check(rest == 0 || lock(s).games == 1, "\(name): the Lock Screen has a row for the others")
    }
    check(lock(all["legs-five"]!) == CardLayout(chance: true, legs: 3, starters: 1, together: true, matchup: true), "five Legs and a Matchup, all of it: \(lock(all["legs-five"]!))")
    check(lock(all["legs-games"]!).legs == 3 && lock(all["legs-games"]!).games == 1, "with other games on, all five Legs stay: \(lock(all["legs-games"]!))")
    check(lock(all["legs-moment"]!).legs == 3 && lock(all["legs-moment"]!).line == 1, "with a moment too: \(lock(all["legs-moment"]!))")
    check(lock(all["starters"]!) == CardLayout(chance: true, starters: 3, matchup: true), "Starters, a row each: \(lock(all["starters"]!))")
    check(lock(all["leg-one"]!) == CardLayout(chance: true, line: 1, legs: 1), "one Leg, and a score: \(lock(all["leg-one"]!))")
    check(lock(all["one"]!).line == 0, "an ordinary play takes no row")
    legs(all)
  }

  static func legs(_ all: [String: CardState]) {
    let five = all["legs-five"]!.stakes[1], open = all["legs-open"]!.stakes[1], mixed = all["legs-mixed"]!.stakes[1]
    check(five.overall == nil && open.overall == "17%", "no chance for the whole of it while a Leg is paused")
    check(five.shown(rows: 3).legs == five.legs && five.shown(rows: 3).more == 0, "all five, in order")
    check(five.shown(rows: 2).legs.map(\.name) == ["Adler", "Marlow", "Dunmore"] && five.shown(rows: 2).more == 2, "short of room, the open ones stay")
    check(mixed.shown(rows: 1).legs.map(\.state) == ["missed"] && mixed.shown(rows: 1).more == 6, "a missed one before any other")
    func says(_ l: CardLeg) -> String { [l.words.now, l.words.need].compactMap { $0 }.joined(separator: "|") }
    check(five.legs.map(says) == ["2|/20 pts", "8|/15 pts", "20+ pts", "7|/15 pts", "0|/10 pts"], "words: \(five.legs.map(says))")
    check(mixed.legs.map(says) == ["win", "+4|by 3+", "118|/220 pts", "first basket", "6|under 10 pts"], "words: \(mixed.legs.map(says))")
    check(five.legs[0].spoken == "Adler, 2 of 20 pts, 58%" && five.legs[2].spoken == "Dawes, 20+ pts, paused", "spoken: \(five.legs[2].spoken)")
    let odd = CardStake(value: "38%", legs: ["void", "later", "open", "hit"].map { CardLeg(name: $0, stat: "pts", target: 20, chance: $0 == "later" ? 40 : nil, state: $0) })
    check(odd.overall == "38%" && odd.legs[0].spoken == "void, 20+ pts, void" && odd.legs[1].spoken == "later, 20+ pts, 40%", "a void Leg doesn't hide the whole's chance; an unknown state is a plain row")
    check(odd.shown(rows: 2).legs.map(\.state) == ["later", "open", "hit"] && odd.shown(rows: 2).more == 1, "a void Leg goes first when there's no room")
    func short(_ t: String) -> String { CardStarter(name: "A", line: t).short(2) }
    check(short("12 PTS 6 REB 1 AST") == "12 PTS 6 REB" && short("12 PTS 6 REB") == "12 PTS 6 REB" && short("2-4 1 RBI 2 R") == "2-4 1 RBI 2 R", "a Starter's first counts")
    let bad = try! JSONDecoder().decode(CardStake.self, from: Data(#"{"name":"x","legs":[{"name":"A","now":"2","chance":140},{"stat":"pts"},7],"moreLegs":-2,"starters":{}}"#.utf8))
    check(bad.legs.count == 1 && bad.legs[0].now == nil && bad.legs[0].chance == nil && bad.moreLegs == 0, "broken Legs cost only themselves")
  }

  static func small() {
    check(readsWhite(on: "#00338D") && !readsWhite(on: "#FFB612") && !readsWhite(on: "#FFFFFF") && readsWhite(on: nil), "lettering reads on a team's color")
    let quiet = luminance((0.5608, 0.5569, 0.5333)) // Muted, in the dark
    for t in ["#E03A3E", "#002B5C", "#FFB612", "#FFFFFF", "#552583", "#007A33", "#000000"] { check((quiet + 0.05) / (luminance(washed(t)!) + 0.05) >= 4.5, "quiet lettering reads on \(t)") }
    check(rgb("#12345") == nil && rgb("red") == nil && rgb("#GG0000") == nil, "a color that isn't one")
    check(cardLink("/?game=gm_1&day=2026-12-26").absoluteString == "sportsline://card/?game=gm_1&day=2026-12-26", "a link")
    for bad in [nil, "", "https://example.com", "//example.com", "game"] { check(cardLink(bad).absoluteString == "sportsline://card/", "\(bad ?? "nil") opens the app") }
    var g = CardGame(state: "live", period: "Q4", clock: "1:42", away: CardTeam(abbr: "BUF", score: 27), home: CardTeam(abbr: "KC", score: 24))
    check(spoken(g, old: false) == "BUF 27, KC 24, Q4, 1:42, live", "spoken: \(spoken(g, old: false))")
    check(spoken(g, old: true) == "BUF 27, KC 24, Q4", "spoken when old: \(spoken(g, old: true))")
    check(spoken(g, old: true, at: 1_798_326_000).hasPrefix("BUF 27, KC 24, Q4, as of "), "spoken when old says since when")
    let m = CardStake(name: "Team Alpha", versus: "Rivals", mine: "98.4", theirs: "87.1")
    check(m.spoken == "Team Alpha 98.4, Rivals 87.1" && CardStake(name: "Bills win", value: "81%").spoken == "Bills win, 81%", "spoken stakes: \(m.spoken)")
    g.state = "final"; g.period = nil; g.clock = nil
    check(spoken(g, old: false) == "BUF 27, KC 24, final", "spoken when final")
  }
}
