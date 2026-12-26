// What fits on the card. Apple may cut off anything past 160 points, so what matters less goes before anything is cut.

import Foundation

struct CardLayout: Equatable {
  /// The win chance, in the rule under the score.
  var chance = false
  /// Rows of the latest: a big moment may need two.
  var line = 0
  /// Rows of Legs, two across.
  var legs = 0
  /// Starters: a row each, or one row for them all (`together`).
  var starters = 0
  var together = false
  /// The other games, in one row: up to two of them, then how many more.
  var others = 0
  var more = 0
  /// A Prediction with no Legs to show.
  var prediction = false
  /// Always the last row.
  var matchup = false

  var games: Int { others + more > 0 ? 1 : 0 }
  var rows: Int { line + legs + starters + games + (prediction ? 1 : 0) + (matchup ? 1 : 0) }

  /// Heights at the ordinary text size.
  enum Size {
    static let hero = 30.0, rule = 9.0, chance = 14.0, row = 18.5
    /// On the Lock Screen: 160, less the card's own margins.
    static let lock = 138.0
    /// Opened from the island: 160, less the camera's row and the margins, as measured in the simulator.
    static let island = 68.0
  }

  func height(_ scale: Double, hero: Double) -> Double {
    guard rows > 0 || chance else { return hero }
    return hero + (chance ? Size.chance * scale : Size.rule) + Double(rows) * Size.row * scale
  }

  /// A big moment and the Viewer's Matchup come first, then their Legs and the other games. The win chance, their
  /// Starters and an ordinary score have what's left.
  static func fit(_ s: CardState, room: Double, hero: Double, scale: Double) -> CardLayout {
    let games = max(0, s.games.count - 1), all = games + s.more
    let own = s.riding.first { $0.kind == "fantasy" }, bet = s.riding.first { $0.kind != "fantasy" }
    var out = CardLayout()
    @discardableResult func keep(_ change: (inout CardLayout) -> Void) -> Bool {
      var next = out
      change(&next)
      guard next.height(scale, hero: hero) <= room else { return false }
      out = next
      return true
    }
    // About what one line holds.
    let long = s.line.map { Double($0.text.count) * scale > 46 } ?? false
    if s.line?.moment == true { keep { $0.line = 1 } }
    if own != nil { keep { $0.matchup = true } }
    if long, out.line == 1 { keep { $0.line = 2 } }
    if let bet { if bet.legs.isEmpty { keep { $0.prediction = true } } else { keep { $0.legs = 1 } } }
    if all > 0 {
      keep {
        // Two and a count are too wide for one row in larger text.
        $0.others = min(games, all > 2 && scale > 1.1 ? 1 : 2)
        $0.more = all - $0.others
      }
    }
    if let bet { while out.legs > 0, out.legs < bet.legRows, keep({ $0.legs += 1 }) {} }
    if hero > 0, let g = s.games.first, g.winChance != nil, !g.final { keep { $0.chance = true } }
    if let own, !own.starters.isEmpty {
      out.together = out.legs > 0 || all > 0
      if out.together { keep { $0.starters = 1 } } else { while out.starters < own.starters.count, keep({ $0.starters += 1 }) {} }
    }
    // A tip-off or a missed shot isn't worth a row, and nothing is shown cut off.
    if let l = s.line, !l.moment, l.scored != nil, !long { keep { $0.line = 1 } }
    return out
  }
}

extension CardStake {
  /// The whole Prediction's chance. Not while a Leg isn't trading: it would count an old price.
  var overall: String? { legs.contains { $0.state == "paused" } ? nil : value }
  /// With one Leg, its row has the chance already.
  private var tail: Int { legs.count + moreLegs > 1 && (overall != nil || moreLegs > 0) ? 1 : 0 }
  var legRows: Int { (legs.count + tail + 1) / 2 }

  /// The Legs for that many rows, in the Prediction's own order, and how many are left out. Short of room, those that
  /// need watching stay: missed, then open, then paused, then hit.
  func shown(rows: Int) -> (legs: [CardLeg], more: Int) {
    guard rows < legRows else { return (legs, moreLegs) }
    let rank = ["missed": 0, "open": 1, "paused": 2, "hit": 3]
    let first = legs.indices.sorted { (rank[legs[$0].state] ?? 1, $0) < (rank[legs[$1].state] ?? 1, $1) }.prefix(max(0, rows * 2 - 1))
    return (first.sorted().map { legs[$0] }, moreLegs + legs.count - first.count)
  }
}

extension CardLeg {
  /// "2/20 pts", rather than only what it needs.
  var counted: Bool { target != nil && now != nil && stat != "spread" }

  /// What it needs, and how far along it is: "2", "/20 pts".
  var words: (now: String?, need: String) {
    let unit = stat.map { " " + $0 } ?? ""
    guard let target else { return (now.map(String.init), stat ?? "") }
    if stat == "spread" { return (now.map { $0 > 0 ? "+\($0)" : $0 < 0 ? "−\(-$0)" : "0" }, "by \(target)+") }
    return (now.map(String.init), now == nil ? "\(target)+\(unit)" : "/\(target)\(unit)")
  }

  var spoken: String {
    let w = words
    var parts = [name, counted ? "\(now!) of \(target!) \(stat ?? "")" : [w.need, w.now].compactMap { $0 }.joined(separator: ", ")]
    if ["hit", "missed", "paused"].contains(state) { parts.append(state) } else if let c = chance { parts.append("\(c)%") }
    return parts.joined(separator: ", ")
  }
}

extension CardState {
  /// What's riding on the large game, less what the moment itself just said ("Bills win 81% ▲22").
  var riding: [CardStake] {
    guard let l = line, l.moment else { return stakes }
    return stakes.filter { $0.name.isEmpty || $0.legs.count > 1 || !l.text.hasPrefix($0.name) }
  }
}

/// A team's color behind lettering: dark enough that what's on it still reads.
func washed(_ hex: String?) -> (r: Double, g: Double, b: Double)? {
  guard let c = rgb(hex) else { return nil }
  let top = max(c.r, c.g, c.b, 0.01), k = min(1, 0.42 / top)
  return (c.r * k, c.g * k, c.b * k)
}

/// White or black lettering, whichever reads better on a team's color (sRGB, as WCAG measures it).
func readsWhite(on hex: String?) -> Bool {
  guard let c = rgb(hex) else { return true }
  let l = [c.r, c.g, c.b].map { $0 <= 0.04045 ? $0 / 12.92 : pow(($0 + 0.055) / 1.055, 2.4) }
  let y = 0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]
  return 1.05 / (y + 0.05) >= (y + 0.05) / 0.05
}

func rgb(_ hex: String?) -> (r: Double, g: Double, b: Double)? {
  guard let hex, hex.hasPrefix("#"), hex.count == 7, let v = UInt32(hex.dropFirst(), radix: 16) else { return nil }
  return (Double(v >> 16 & 255) / 255, Double(v >> 8 & 255) / 255, Double(v & 255) / 255)
}

/// Where a tap goes: only ever a page of ours (`alerts::target` reads it).
func cardLink(_ path: String?) -> URL {
  let home = URL(string: "sportsline://card/")!
  guard let path, path.hasPrefix("/"), !path.hasPrefix("//") else { return home }
  return URL(string: "sportsline://card" + path) ?? home
}

/// What VoiceOver says of a game.
func spoken(_ g: CardGame, old: Bool) -> String {
  func side(_ t: CardTeam) -> String { [t.abbr, t.score.map(String.init)].compactMap { $0 }.joined(separator: " ") }
  var parts = [side(g.away), side(g.home)]
  if g.final { parts.append("final") } else if g.state == "delayed" { parts.append("delayed") }
  if let p = g.period { parts.append(p) }
  if !old, let c = g.clock { parts.append(c) }
  if g.live, !old { parts.append("live") }
  return parts.joined(separator: ", ")
}
