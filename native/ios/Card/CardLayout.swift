// What fits on the card. Apple may cut off anything past 160 points, so what matters less goes before anything is cut.

import Foundation

struct CardLayout: Equatable {
  var line = false
  var stakes = 0
  /// The other games, in one row: up to two of them, then how many more.
  var others = 0
  /// "+3 more": theirs that aren't shown.
  var more = 0

  var rows: Int { others + more > 0 ? 1 : 0 }

  /// Heights at the ordinary text size, with the space above each.
  enum Size {
    static let hero = 44.0, line = 25.0, rule = 17.0, row = 24.0, stake = 23.0
    /// On the Lock Screen: 160, less the card's own margins.
    static let lock = 134.0
    /// Opened from the island: 160, less the camera's row and the margins, as measured in the simulator.
    static let island = 68.0
  }

  func height(_ scale: Double, hero: Double) -> Double {
    var h = line ? Size.line : 0
    h += Double(rows) * Size.row + Double(stakes) * Size.stake
    if rows + stakes > 0 { h += Size.rule }
    return h * scale + hero * scale
  }

  /// First a big moment. Then what's the Viewer's own, their Matchup or else a Prediction: whatever else is on, it keeps
  /// the last row. Then the other games, an ordinary play, and anything more that's riding on the large one.
  static func fit(_ s: CardState, room: Double, hero: Double, scale: Double) -> CardLayout {
    let games = max(0, s.games.count - 1), all = games + s.more, stakes = s.riding.count
    var out = CardLayout()
    func keep(_ change: (inout CardLayout) -> Void) {
      var next = out
      change(&next)
      if next.height(scale, hero: hero) <= room { out = next }
    }
    func line(_ moment: Bool) { if let l = s.line, l.moment == moment { keep { $0.line = true } } }
    line(true)
    if stakes > 0 { keep { $0.stakes = 1 } }
    if all > 0 {
      keep {
        // Two and a count are too wide for one row in larger text.
        $0.others = min(games, all > 2 && scale > 1.1 ? 1 : 2)
        $0.more = all - $0.others
      }
    }
    line(false)
    if stakes > 1, all == 0, out.stakes == 1 { keep { $0.stakes = 2 } }
    return out
  }
}

extension CardState {
  /// What's riding on the large game, less what the moment itself just said ("Bills win 81% ▲22").
  var riding: [CardStake] {
    guard let l = line, l.moment else { return stakes }
    return stakes.filter { $0.name.isEmpty || !l.text.hasPrefix($0.name) }
  }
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
