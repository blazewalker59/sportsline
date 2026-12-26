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
      LockCard(s: context.state, old: context.isStale)
        .activityBackgroundTint(Ink.card)
        .activitySystemActionForegroundColor(Ink.fg)
        .widgetURL(cardLink(context.state.games.first?.url))
    } dynamicIsland: { context in
      let s = context.state, old = context.isStale, g = s.games.first
      return DynamicIsland {
        DynamicIslandExpandedRegion(.leading) {
          if let g { Side(t: g.away, trailing: false, hot: s.hot("away", old), size: 28).opacity(old ? 0.62 : 1).padding(.leading, 6).padding(.top, 10).says(spoken(g, old: old)) }
        }
        DynamicIslandExpandedRegion(.trailing) {
          if let g { Side(t: g.home, trailing: true, hot: s.hot("home", old), size: 28).opacity(old ? 0.62 : 1).padding(.trailing, 6).padding(.top, 10).accessibilityHidden(true) }
        }
        DynamicIslandExpandedRegion(.center) {
          if let g { Clock(g: g, at: s.at, old: old, across: true).padding(.top, 2).accessibilityHidden(true) }
        }
        DynamicIslandExpandedRegion(.bottom) {
          Under(s: s, old: old, room: CardLayout.Size.island, hero: 0).opacity(old ? 0.62 : 1).padding(.horizontal, 6)
        }
      } compactLeading: {
        if let g { Compact(t: g.away, trailing: false, hot: s.hot("away", old), old: old).says(spoken(g, old: old)) }
      } compactTrailing: {
        if let g { Compact(t: g.home, trailing: true, hot: s.hot("home", old), old: old).accessibilityHidden(true) }
      } minimal: {
        if let g { Minimal(g: g, old: old).says(spoken(g, old: old)) }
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
}

// ---------------------------------------------------------------- Lock Screen

struct LockCard: View {
  let s: CardState
  let old: Bool
  @Environment(\.isLuminanceReduced) private var dim

  var body: some View {
    VStack(spacing: 0) {
      if let g = s.games.first {
        HStack(spacing: 0) {
          Side(t: g.away, trailing: false, hot: s.hot("away", old), size: 40)
          Spacer(minLength: 4)
          Clock(g: g, at: s.at, old: old)
          Spacer(minLength: 4)
          Side(t: g.home, trailing: true, hot: s.hot("home", old), size: 40)
        }
        .frame(minHeight: CardLayout.Size.hero)
        .says(spoken(g, old: old))
      }
      Under(s: s, old: old, room: CardLayout.Size.lock, hero: CardLayout.Size.hero)
    }
    .padding(.horizontal, 17)
    .padding(.vertical, 13)
    .foregroundStyle(Ink.fg)
    .opacity(old || dim ? 0.62 : 1)
    // iOS takes the tint for black in the dark, so the card fills itself.
    .background(Ink.card)
    .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
  }
}

/// A side of the large game: its logo at the edge and its score toward the middle.
struct Side: View {
  let t: CardTeam
  let trailing: Bool
  let hot: Bool
  let size: CGFloat

  var body: some View {
    HStack(spacing: 10) {
      if !trailing { Badge(t: t, size: size) }
      Text(t.score.map(String.init) ?? "–")
        .font(.system(size: size, weight: .bold)).monospacedDigit().tracking(-1)
        .foregroundStyle(hot ? Ink.live : Ink.fg)
        .contentTransition(.numericText())
        .lineLimit(1).fixedSize()
      if trailing { Badge(t: t, size: size) }
    }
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
  /// On one line: the opened island has less height.
  var across = false

  var body: some View {
    let way = across ? AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: 6)) : AnyLayout(VStackLayout(spacing: 1))
    way {
      HStack(spacing: 5) {
        if g.live, !old { Circle().fill(Ink.live).frame(width: 7, height: 7) }
        Text(first).font(.system(.callout, weight: .semibold))
      }
      if old, !g.final, let at {
        Text(Date(timeIntervalSince1970: at), style: .time).font(.system(.footnote, weight: .medium)).foregroundStyle(Ink.muted)
      } else if !old, let c = g.clock {
        Text(c).font(.system(.footnote, design: .monospaced, weight: .medium)).foregroundStyle(Ink.muted)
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
    let fit = CardLayout.fit(s, room: room, hero: hero, scale: scale)
    VStack(spacing: 0) {
      if fit.line, let l = s.line {
        Text(l.text)
          .font(.system(.subheadline, weight: l.moment && !old ? .semibold : .regular))
          .lineLimit(1).minimumScaleFactor(0.85)
          .frame(maxWidth: .infinity, alignment: .leading)
          .padding(.top, 7)
      }
      if fit.rows + fit.stakes > 0 {
        Rectangle().fill(Ink.muted.opacity(0.3)).frame(height: 1).padding(.top, 11).padding(.bottom, 5)
      }
      ForEach(0..<fit.rows, id: \.self) { r in
        HStack(spacing: 14) {
          cell(r * 2, fit)
          // One alone has the whole width.
          if fit.others + min(fit.more, 1) > 1 { cell(r * 2 + 1, fit) }
        }
        .padding(.top, 5)
      }
      ForEach(Array(s.riding.prefix(fit.stakes).enumerated()), id: \.offset) { _, k in
        Link(destination: cardLink(k.url)) { Stake(k: k) }.padding(.top, 5)
      }
    }
    .foregroundStyle(Ink.fg)
  }

  @ViewBuilder private func cell(_ i: Int, _ fit: CardLayout) -> some View {
    Group {
      if i < fit.others {
        let g = s.games[i + 1]
        Link(destination: cardLink(g.url)) { Small(g: g, old: old) }
      } else if i == fit.others, fit.more > 0 {
        Text("+\(fit.more) more").font(.system(.footnote, weight: .medium)).foregroundStyle(Ink.muted)
      } else {
        Color.clear.frame(height: 1).accessibilityHidden(true)
      }
    }
    .frame(maxWidth: .infinity, alignment: .leading)
  }
}

/// Another game, in half the width.
struct Small: View {
  let g: CardGame
  let old: Bool

  var body: some View {
    HStack(spacing: 5) {
      side(g.away)
      side(g.home)
      Spacer(minLength: 2)
      Text(g.final ? "Final" : g.state == "delayed" ? "Delayed" : g.period ?? "").foregroundStyle(Ink.muted)
    }
    .font(.system(.footnote, weight: .medium)).monospacedDigit()
    .lineLimit(1).minimumScaleFactor(0.7)
    .says(spoken(g, old: old))
  }

  private func side(_ t: CardTeam) -> some View {
    HStack(spacing: 4) {
      Text(t.abbr).foregroundStyle(Ink.muted)
      Text(t.score.map(String.init) ?? "–").fontWeight(.semibold).fixedSize() // the letters give way first
    }
  }
}

/// What's riding on the large game: a Matchup's score, or a Prediction's chance.
struct Stake: View {
  let k: CardStake

  var body: some View {
    HStack(spacing: 8) {
      HStack(spacing: 4) {
        Text(k.name).fontWeight(.semibold).layoutPriority(1)
        if let v = k.versus { Text("vs \(v)").foregroundStyle(Ink.muted) }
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
    .font(.system(.subheadline)).monospacedDigit()
    .lineLimit(1)
    .accessibilityElement(children: .combine)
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
  let old: Bool

  var body: some View {
    VStack(spacing: -2) {
      Text(g.away.score.map(String.init) ?? "–")
      Text(g.home.score.map(String.init) ?? "–")
    }
    .font(.system(size: 11, weight: .bold)).monospacedDigit().minimumScaleFactor(0.7)
    .foregroundStyle(Ink.fg)
    .opacity(old ? 0.55 : 1)
    .environment(\.colorScheme, .dark)
  }
}
