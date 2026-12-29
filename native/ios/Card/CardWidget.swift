// The live card: the Lock Screen (and StandBy, and a banner where there's no Dynamic Island) and the Dynamic Island.
// The server says what's on it and in what order; this only draws it.

import ActivityKit
import SwiftUI
import WidgetKit

@main
struct CardBundle: WidgetBundle {
  var body: some Widget { CardWidget() }
}

struct CardWidget: Widget {
  var body: some WidgetConfiguration {
    ActivityConfiguration(for: SportslineCard.self) { context in
      LockCard(s: context.state, old: context.isStale, look: Look(context.attributes))
        .activityBackgroundTint(Ink.card)
        .activitySystemActionForegroundColor(Ink.fg)
        .widgetURL(cardLink(context.state.games.first?.url))
    } dynamicIsland: { context in
      let s = context.state, old = context.isStale, g = s.games.first
      return DynamicIsland {
        DynamicIslandExpandedRegion(.leading) {
          if let g { Side(t: g.away, trailing: false, hot: s.hot("away", old), size: 28).opacity(old ? 0.62 : 1).padding(.leading, 6).padding(.top, 10).says(spoken(g, old: old, at: s.at)) }
        }
        DynamicIslandExpandedRegion(.trailing) {
          if let g { Side(t: g.home, trailing: true, hot: s.hot("home", old), size: 28).opacity(old ? 0.62 : 1).padding(.trailing, 6).padding(.top, 10).accessibilityHidden(true) }
        }
        DynamicIslandExpandedRegion(.center) {
          if let g { Clock(g: g, at: s.at, old: old).padding(.top, 2).accessibilityHidden(true) }
        }
        DynamicIslandExpandedRegion(.bottom) {
          Under(s: s, old: old, room: CardLayout.Size.island, hero: 0).opacity(old ? 0.62 : 1).padding(.horizontal, 6)
        }
      } compactLeading: {
        if let g { Compact(t: g.away, trailing: false, hot: s.hot("away", old), old: old).says(spoken(g, old: old, at: s.at)) }
      } compactTrailing: {
        if let g { Compact(t: g.home, trailing: true, hot: s.hot("home", old), old: old).accessibilityHidden(true) }
      } minimal: {
        if let g { Minimal(g: g, away: s.hot("away", old), home: s.hot("home", old), old: old).says(spoken(g, old: old, at: s.at)) }
      }
      .keylineTint(Ink.muted)
      .widgetURL(cardLink(g?.url))
    }
  }
}

extension CardState {
  /// That side's score is the news.
  fileprivate func hot(_ side: String, _ old: Bool) -> Bool { !old && line?.scored == side && games.first?.live == true }
}

extension View {
  /// One thing to VoiceOver, in words.
  fileprivate func says(_ words: String) -> some View { accessibilityElement(children: .ignore).accessibilityLabel(words) }
}

/// Signal's colors (src/ui/theme.rs), for the Lock Screen's light and dark.
enum Ink {
  static let card = Color("Card")
  static let fg = Color("Ink")
  static let muted = Color("Muted")
  static let live = Color("Live")
  static let hit = Color("Hit")
  static let missed = Color("Missed")
}

/// The teams' colors behind the Lock Screen's card, or plain dark.
private let teamColors = true

/// How to draw it. A development build can ask for any of them by the card's id (ios/Bridge).
private struct Look {
  var wash = teamColors
  var dim = false
  var full = false

  init(_ a: SportslineCard) {
    #if DEBUG
    let asked = a.cardId.split(separator: "_")
    if asked.contains("wash") { wash = true }
    dim = asked.contains("dim")
    full = asked.contains("full")
    #endif
  }
}

// ---------------------------------------------------------------- Lock Screen

private struct LockCard: View {
  let s: CardState
  let old: Bool
  let look: Look
  @Environment(\.isLuminanceReduced) private var reduced
  @Environment(\.isActivityFullscreen) private var fullscreen
  @Environment(\.colorScheme) private var scheme
  /// Always-on. iOS lowers the screen itself: the words stay as they are, and only what's filled goes.
  private var dim: Bool { reduced || look.dim }
  /// StandBy, which has a background of its own.
  private var full: Bool { fullscreen || look.full }

  var body: some View {
    VStack(spacing: 0) {
      if let g = s.games.first {
        ViewThatFits(in: .horizontal) {
          hero(g, names: true)
          hero(g, names: false)
        }
        .frame(height: CardLayout.Size.hero)
        .says(spoken(g, old: old, at: s.at))
      } else {
        Text("Sportsline").font(.system(.footnote, weight: .semibold)).frame(maxWidth: .infinity, alignment: .leading).frame(height: CardLayout.Size.hero)
      }
      Under(s: s, old: old, room: CardLayout.Size.lock, hero: CardLayout.Size.hero)
    }
    .padding(.horizontal, 17)
    .padding(.vertical, 11)
    .foregroundStyle(Ink.fg)
    .opacity(old ? 0.62 : 1)
    .background {
      if look.wash, !old, !dim, !full, let g = s.games.first, let a = washed(g.away.color), let h = washed(g.home.color) {
        LinearGradient(
          stops: [
            .init(color: Color(.sRGB, red: a.r, green: a.g, blue: a.b), location: 0), .init(color: .clear, location: 0.45), .init(color: .clear, location: 0.55),
            .init(color: Color(.sRGB, red: h.r, green: h.g, blue: h.b), location: 1),
          ], startPoint: .topLeading, endPoint: .topTrailing
        )
        .mask(LinearGradient(colors: [.black.opacity(0.85), .clear], startPoint: .top, endPoint: .init(x: 0.5, y: 0.75)))
      }
    }
    // iOS takes the tint for black in the dark, so the card fills itself.
    .background(dim || full ? Color.black : Ink.card)
    .environment(\.colorScheme, dim || full ? .dark : scheme)
    .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
  }

  private func hero(_ g: CardGame, names: Bool) -> some View {
    HStack(spacing: 0) {
      Side(t: g.away, trailing: false, hot: s.hot("away", old), size: 28, named: names)
      Spacer(minLength: 6)
      Clock(g: g, at: s.at, old: old)
      Spacer(minLength: 6)
      Side(t: g.home, trailing: true, hot: s.hot("home", old), size: 28, named: names)
    }
  }
}

/// A side of the large game: its logo at the edge and its score toward the middle.
struct Side: View {
  let t: CardTeam
  let trailing: Bool
  let hot: Bool
  let size: CGFloat
  /// With its letters: only where the logo alone would leave room.
  var named = false

  var body: some View {
    HStack(spacing: 7) {
      if !trailing { Badge(t: t, size: size) }
      if !trailing { letters }
      Text(t.score.map(String.init) ?? "–")
        .font(.system(size: size, weight: .bold)).monospacedDigit().tracking(-0.8)
        .foregroundStyle(hot ? Ink.live : Ink.fg)
        .contentTransition(.numericText())
        .lineLimit(1).fixedSize()
      if trailing { letters }
      if trailing { Badge(t: t, size: size) }
    }
  }

  @ViewBuilder private var letters: some View {
    if named, !t.abbr.isEmpty { Text(t.abbr).font(.system(size: 13, weight: .semibold)).foregroundStyle(Ink.muted).fixedSize() }
  }
}

struct Badge: View {
  let t: CardTeam
  let size: CGFloat

  var body: some View {
    if let name = t.logo, UIImage(named: name) != nil {
      Image(name).resizable().scaledToFit().frame(width: size, height: size)
    } else {
      let c = rgb(t.color)
      Text(t.abbr)
        .font(.system(size: size * 0.34, weight: .bold)).lineLimit(1).minimumScaleFactor(0.5).padding(2)
        .foregroundStyle(c == nil ? Ink.fg : readsWhite(on: t.color) ? .white : .black)
        .frame(width: size, height: size)
        .background(Circle().fill(c.map { Color(.sRGB, red: $0.r, green: $0.g, blue: $0.b) } ?? Ink.muted.opacity(0.35)))
        .overlay(Circle().strokeBorder(Ink.muted.opacity(0.35), lineWidth: 0.5))
    }
  }
}

/// Where the game is. Out of date, only when we last knew.
struct Clock: View {
  let g: CardGame
  let at: Double?
  let old: Bool

  var body: some View {
    HStack(spacing: 5) {
      if g.live, !old { Circle().fill(Ink.live).frame(width: 6, height: 6) }
      Text(first).font(.system(.footnote, weight: .semibold))
      if old, !g.final, let at {
        Text(Date(timeIntervalSince1970: at), style: .time).font(.system(.footnote, weight: .medium)).foregroundStyle(Ink.muted)
      } else if !old, let c = g.clock {
        Text(c).font(.system(.footnote, weight: .medium)).monospacedDigit().foregroundStyle(Ink.muted)
      }
    }
    .foregroundStyle(Ink.fg)
    .lineLimit(1).fixedSize()
  }

  private var first: String {
    if g.final { return "Final" }
    if g.state == "delayed" { return "Delayed" }
    return g.period ?? ""
  }
}

// ---------------------------------------------------------------- Under the large game

struct Under: View {
  let s: CardState
  let old: Bool
  let room: Double
  let hero: Double
  @Environment(\.dynamicTypeSize) private var type

  /// How much taller lines are than at the ordinary size.
  private var scale: Double {
    switch type {
    case ...DynamicTypeSize.large: 1
    case .xLarge: 1.1
    case .xxLarge: 1.2
    default: 1.32
    }
  }

  var body: some View {
    let fit = CardLayout.fit(s, room: room, hero: hero, scale: scale), row = CardLayout.Size.row * scale
    let own = s.riding.first { $0.kind == "fantasy" }, bet = s.riding.first { $0.kind != "fantasy" }
    VStack(spacing: 0) {
      if fit.chance, let c = s.games.first?.winChance {
        Chance(home: c, teams: s.games[0]).frame(height: CardLayout.Size.chance * scale)
      } else if fit.rows > 0 {
        Rectangle().fill(Ink.muted.opacity(0.3)).frame(height: 1).padding(.top, 5).padding(.bottom, 3)
      }
      if fit.line > 0, let l = s.line {
        Text(l.text)
          .fontWeight(l.moment && !old ? .semibold : .regular)
          .lineLimit(fit.line).minimumScaleFactor(0.8)
          .frame(maxWidth: .infinity, alignment: .leading)
          .frame(height: row * Double(fit.line))
      }
      if fit.legs > 0, let bet {
        Link(destination: cardLink(bet.url)) { Legs(k: bet, rows: fit.legs, row: row) }
      }
      if fit.prediction, let bet {
        Link(destination: cardLink(bet.url)) { Stake(k: bet) }.frame(height: row)
      }
      if fit.games > 0 {
        // One fewer, and counted, before a team's letters are cut off.
        ViewThatFits(in: .horizontal) {
          ForEach((0...fit.others).reversed(), id: \.self) { n in others(n, more: fit.more + fit.others - n) }
        }
        .frame(maxWidth: .infinity, alignment: .leading).frame(height: row)
      }
      if fit.starters > 0, let own {
        if fit.together {
          ViewThatFits(in: .horizontal) {
            // All of them, with fewer counts each if need be, before one is left out.
            // (One flat list: SwiftUI stops the extension for a ForEach within a ForEach here.)
            ForEach((2..<own.starters.count * 2 + 2).reversed(), id: \.self) { i in
              Starters(all: Array(own.starters.prefix(i / 2)), counts: 2 + i % 2)
            }
          }
          .frame(maxWidth: .infinity, alignment: .leading).frame(height: row)
        } else {
          ForEach(Array(own.starters.prefix(fit.starters).enumerated()), id: \.offset) { _, p in
            HStack(spacing: 6) {
              Text(p.name).fontWeight(.medium)
              Text(p.line).foregroundStyle(Ink.muted)
              Spacer(minLength: 4)
              if let n = p.points { Text(n).fontWeight(.medium).fixedSize() }
            }
            .minimumScaleFactor(0.8).frame(height: row).accessibilityElement(children: .combine)
          }
        }
      }
      if fit.matchup, let own {
        Link(destination: cardLink(own.url)) { Stake(k: own) }.frame(height: row)
      }
    }
    .font(.system(.footnote)).monospacedDigit().lineLimit(1)
    .foregroundStyle(Ink.fg)
  }

  private func others(_ n: Int, more: Int) -> some View {
    HStack(spacing: 0) {
      ForEach(0..<n, id: \.self) { i in
        let g = s.games[i + 1]
        Link(destination: cardLink(g.url)) { Small(g: g, old: old) }
        if i < n - 1 || more > 0 { Spacer(minLength: 10) }
      }
      if more > 0 { Text("+\(more) more").fontWeight(.medium).foregroundStyle(Ink.muted).fixedSize() }
    }
  }
}

/// The rule under the score, split where each side's chance to win is.
struct Chance: View {
  let home: Int
  let teams: CardGame

  var body: some View {
    HStack(spacing: 7) {
      Text("\(100 - home)%")
      GeometryReader { r in
        HStack(spacing: 2) {
          Capsule().fill(Ink.muted.opacity(home > 50 ? 0.4 : 0.95)).frame(width: max(2, (r.size.width - 2) * Double(100 - home) / 100))
          Capsule().fill(Ink.muted.opacity(home >= 50 ? 0.95 : 0.4))
        }
      }
      .frame(height: 2)
      Text("\(home)%")
    }
    .font(.system(.caption2, weight: .medium)).foregroundStyle(Ink.muted)
    .says("Chance to win: \(teams.away.abbr) \(100 - home)%, \(teams.home.abbr) \(home)%")
  }
}

/// A Prediction's Legs, two across, then the whole of it.
struct Legs: View {
  let k: CardStake
  let rows: Int
  let row: Double

  var body: some View {
    let (legs, more) = k.shown(rows: rows)
    VStack(spacing: 0) {
      if k.legs.count + k.moreLegs == 1, let l = legs.first {
        Leg(l: l).frame(height: row)
      } else {
        ForEach(0..<rows, id: \.self) { r in
          HStack(spacing: 16) {
            if r * 2 < legs.count { Leg(l: legs[r * 2]) }
            if r * 2 + 1 < legs.count { Leg(l: legs[r * 2 + 1]) } else { whole(more) }
          }
          .frame(height: row)
        }
      }
    }
  }

  private func whole(_ more: Int) -> some View {
    HStack(spacing: 4) {
      if more > 0 { Text("+\(more) more").foregroundStyle(Ink.muted) }
      Spacer(minLength: 2)
      if let v = k.overall {
        if more == 0 { Text("All").foregroundStyle(Ink.muted) }
        Text(v).fontWeight(.bold)
      }
    }
    .frame(maxWidth: .infinity)
    .says([more > 0 ? "\(more) more" : nil, k.overall.map { "All, \($0)" }].compactMap { $0 }.joined(separator: ", "))
    .accessibilityHidden(more == 0 && k.overall == nil)
  }
}

struct Leg: View {
  let l: CardLeg

  var body: some View {
    HStack(spacing: 6) {
      // The unit goes before a name is cut off.
      ViewThatFits(in: .horizontal) {
        said(unit: true)
        if l.counted { said(unit: false) }
        said(unit: !l.counted).minimumScaleFactor(0.7)
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      end.fixedSize()
    }
    .strikethrough(l.state == "void")
    .opacity(l.state == "paused" || l.state == "void" ? 0.6 : 1)
    .frame(maxWidth: .infinity)
    .says(l.spoken)
  }

  private func said(unit: Bool) -> some View {
    let w = l.words
    return HStack(spacing: 4) {
      Text(l.name).fontWeight(.medium)
      if l.counted {
        Text(w.now!).fontWeight(.bold) + Text(unit ? w.need : "/\(l.target!)").foregroundColor(Ink.muted)
      } else {
        Text(w.need).foregroundStyle(Ink.muted)
        if let n = w.now { Text(n).fontWeight(.bold) }
      }
    }
  }

  /// How it stands, where its chance was.
  @ViewBuilder private var end: some View {
    switch l.state {
    case "hit": Image(systemName: "checkmark.circle.fill").foregroundStyle(Ink.hit)
    case "missed": Image(systemName: "xmark.circle.fill").foregroundStyle(Ink.missed)
    case "paused": Image(systemName: "pause.circle").foregroundStyle(Ink.muted)
    case "void": Image(systemName: "minus").foregroundStyle(Ink.muted)
    default: if let c = l.chance { Text("\(c)%").fontWeight(.semibold) }
    }
  }
}

/// The Viewer's Starters in one row, as many as fit whole.
struct Starters: View {
  let all: [CardStarter]
  let counts: Int

  var body: some View {
    HStack(spacing: 12) {
      ForEach(Array(all.enumerated()), id: \.offset) { _, p in
        HStack(spacing: 4) {
          Text(p.name).fontWeight(.medium)
          Text(p.short(counts)).foregroundStyle(Ink.muted)
        }
      }
    }
    .fixedSize()
    .accessibilityElement(children: .combine)
  }
}

/// Another game, in a row of them.
struct Small: View {
  let g: CardGame
  let old: Bool

  var body: some View {
    HStack(spacing: 5) {
      side(g.away)
      side(g.home)
      Text(g.final ? "Final" : g.state == "delayed" ? "Delayed" : g.period ?? "").foregroundStyle(Ink.muted)
    }
    .fontWeight(.medium)
    .fixedSize()
    .says(spoken(g, old: old))
  }

  private func side(_ t: CardTeam) -> some View {
    HStack(spacing: 4) {
      Text(t.abbr).foregroundStyle(Ink.muted)
      Text(t.score.map(String.init) ?? "–").fontWeight(.semibold)
    }
  }
}

/// What's riding on the large game: a Matchup's score, or a Prediction's chance.
struct Stake: View {
  let k: CardStake

  var body: some View {
    HStack(spacing: 8) {
      // The other side's name goes before either is cut off.
      ViewThatFits(in: .horizontal) {
        if let v = k.versus {
          HStack(spacing: 4) {
            Text(k.name).fontWeight(.semibold)
            Text("vs \(v)").foregroundStyle(Ink.muted)
          }
        }
        Text(k.name).fontWeight(.semibold)
      }
      Spacer(minLength: 4)
      if let v = k.value {
        Text(v).fontWeight(.semibold).fixedSize()
      } else if let m = k.mine {
        HStack(spacing: 4) {
          Text(m).fontWeight(.semibold)
          if let t = k.theirs { Text("– \(t)").foregroundStyle(Ink.muted) }
        }
        .fixedSize()
      }
    }
    .says(k.spoken)
  }
}

// ---------------------------------------------------------------- Dynamic Island

struct Compact: View {
  let t: CardTeam
  let trailing: Bool
  let hot: Bool
  let old: Bool

  var body: some View {
    HStack(spacing: 5) {
      if !trailing { Badge(t: t, size: 22) }
      Text(t.score.map(String.init) ?? "–")
        .font(.system(size: 15, weight: .bold)).monospacedDigit()
        .foregroundStyle(hot ? Ink.live : Ink.fg)
      if trailing { Badge(t: t, size: 22) }
    }
    .opacity(old ? 0.55 : 1)
    .environment(\.colorScheme, .dark)
  }
}

/// Beside another app's: the score alone.
struct Minimal: View {
  let g: CardGame
  /// Whose score is the news.
  let away: Bool
  let home: Bool
  let old: Bool

  var body: some View {
    VStack(spacing: -2) {
      Text(g.away.score.map(String.init) ?? "–").foregroundStyle(away ? Ink.live : Ink.fg)
      Text(g.home.score.map(String.init) ?? "–").foregroundStyle(home ? Ink.live : Ink.fg)
    }
    .font(.system(size: 11, weight: .bold)).monospacedDigit().minimumScaleFactor(0.7)
    .opacity(old ? 0.55 : 1)
    .environment(\.colorScheme, .dark)
  }
}
