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
    check(all.count == 13, "every sample was read: \(all.count)")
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
      for k in [1, 1.1, 1.2, 1.32] {
        let l = lock(s, k), i = island(s, k)
        check(l.height(k, hero: CardLayout.Size.hero) <= CardLayout.Size.lock, "\(name) at \(k) fits the Lock Screen: \(l)")
        check(i.height(k, hero: 0) <= CardLayout.Size.island, "\(name) at \(k) fits the island: \(i)")
        for f in [l, i] {
          check(!(s.line?.moment ?? false) || f.line, "\(name) at \(k): the moment is always there")
          check(f.rows == 0 || f.others + f.more == rest, "\(name) at \(k): every other game is shown or counted")
        }
      }
      check(s.riding.isEmpty || (lock(s).stakes > 0 && island(s).stakes > 0), "\(name): what's theirs is always there")
      check(lock(s).others + lock(s).more == rest, "\(name): the Lock Screen has a row for the others")
    }
    check(lock(all["one"]!) == CardLayout(line: true, stakes: 2), "one: the play, the Matchup and the Prediction")
    check(lock(all["two"]!) == CardLayout(line: true, stakes: 1, others: 1), "two: the other game, then the Matchup")
    check(lock(all["four"]!) == CardLayout(line: true, stakes: 1, others: 2, more: 1), "four: \(lock(all["four"]!))")
    check(lock(all["many"]!) == CardLayout(line: true, stakes: 1, others: 2, more: 4), "many: \(lock(all["many"]!))")
    check(island(all["four"]!) == CardLayout(stakes: 1, others: 2, more: 1), "the island, four: \(island(all["four"]!))")
    check(island(all["many"]!) == CardLayout(line: true, stakes: 1), "the island, a moment: it and the Matchup")
    check(all["swing"]!.riding.isEmpty, "swing: the chance is said once")
    var none = all["four"]!
    none.stakes = []
    check(lock(none).others == 2 && lock(none).more == 1, "nothing riding: the others still have one row")
  }

  static func small() {
    check(readsWhite(on: "#00338D") && !readsWhite(on: "#FFB612") && !readsWhite(on: "#FFFFFF") && readsWhite(on: nil), "lettering reads on a team's color")
    check(rgb("#12345") == nil && rgb("red") == nil && rgb("#GG0000") == nil, "a color that isn't one")
    check(cardLink("/?game=gm_1&day=2026-12-26").absoluteString == "sportsline://card/?game=gm_1&day=2026-12-26", "a link")
    for bad in [nil, "", "https://example.com", "//example.com", "game"] { check(cardLink(bad).absoluteString == "sportsline://card/", "\(bad ?? "nil") opens the app") }
    var g = CardGame(state: "live", period: "Q4", clock: "1:42", away: CardTeam(abbr: "BUF", score: 27), home: CardTeam(abbr: "KC", score: 24))
    check(spoken(g, old: false) == "BUF 27, KC 24, Q4, 1:42, live", "spoken: \(spoken(g, old: false))")
    check(spoken(g, old: true) == "BUF 27, KC 24, Q4", "spoken when old: \(spoken(g, old: true))")
    g.state = "final"; g.period = nil; g.clock = nil
    check(spoken(g, old: false) == "BUF 27, KC 24, final", "spoken when final")
  }
}
