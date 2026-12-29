// What the live card says, as the server sends it (docs/design/iphone.md, "The live card"). The app and the card's
// extension both build this file. iOS drops an update it can't decode without a word, so every field is read by
// itself: a missing, broken or unknown one is left out and the rest is drawn.

#if os(iOS)
import ActivityKit
#endif
import Foundation

#if os(iOS)
/// The server names this type in a start (`attributes-type`): never rename it.
struct SportslineCard: ActivityAttributes {
  typealias ContentState = CardState
  let cardId: String
}
#endif

struct CardState: Codable, Hashable {
  /// When these facts were read, in epoch seconds.
  var at: Double?
  var games: [CardGame] = []
  /// Theirs too, and live, but there was no room to send them.
  var more = 0
  var line: CardLine?
  var stakes: [CardStake] = []
}

struct CardGame: Codable, Hashable {
  var id = ""
  var state = ""
  var period: String?
  var clock: String?
  var away = CardTeam()
  var home = CardTeam()
  var url: String?
  /// The home team's, in percent.
  var winChance: Int?

  var live: Bool { state == "live" }
  var final: Bool { state == "final" }
}

struct CardTeam: Codable, Hashable {
  var abbr = ""
  var logo: String?
  var color: String?
  var score: Int?
}

struct CardLine: Codable, Hashable {
  var text = ""
  var moment = false
  var scored: String?
}

struct CardStake: Codable, Hashable {
  var kind = ""
  var name = ""
  var versus: String?
  var mine: String?
  var theirs: String?
  var value: String?
  var url: String?
  /// A Prediction's Legs, in its own order, and how many more it has.
  var legs: [CardLeg] = []
  var moreLegs = 0
  /// The Viewer's own Starters in the large game.
  var starters: [CardStarter] = []
}

struct CardLeg: Codable, Hashable {
  var name = ""
  /// What's counted ("pts"), or the whole of it when there's no `target` ("win").
  var stat: String?
  var now: Int?
  var target: Int?
  var chance: Int?
  /// "open", "hit", "missed", "paused" or "void" (closed with neither). Any other is drawn as a plain row.
  var state = ""
}

struct CardStarter: Codable, Hashable {
  var name = ""
  var line = ""
  var points: String?
}

// ---------------------------------------------------------------- Reading

private struct Field: CodingKey {
  let stringValue: String
  var intValue: Int? { nil }
  init(_ s: String) { stringValue = s }
  init?(stringValue: String) { self.init(stringValue) }
  init?(intValue: Int) { nil }
}

/// An entry of a list, or nothing when it's broken: the others stay.
private struct Maybe<T: Decodable>: Decodable {
  let value: T?
  init(from d: Decoder) throws { value = try? T(from: d) }
}

extension KeyedDecodingContainer where K == Field {
  fileprivate func get<T: Decodable>(_ key: String) -> T? { (try? decodeIfPresent(T.self, forKey: Field(key))) ?? nil }
  fileprivate func text(_ key: String) -> String? { (get(key) as String?).flatMap { $0.isEmpty ? nil : $0 } }
  fileprivate func list<T: Decodable>(_ key: String) -> [T] { (get(key) as [Maybe<T>]?)?.compactMap(\.value) ?? [] }
  /// A score far out of range isn't one.
  fileprivate func percent(_ key: String) -> Int? { whole(key).flatMap { (0...100).contains($0) ? $0 : nil } }
  fileprivate func whole(_ key: String) -> Int? { (get(key) as Double?).flatMap { abs($0) < 100_000 ? Int($0) : nil } }
}

extension CardState {
  init(from d: Decoder) throws {
    let c = try d.container(keyedBy: Field.self)
    at = c.get("at")
    games = c.list("games")
    more = max(0, c.whole("more") ?? 0)
    line = c.get("line")
    stakes = c.list("stakes")
  }
}

extension CardGame {
  init(from d: Decoder) throws {
    let c = try d.container(keyedBy: Field.self)
    // With a side missing there's no game to draw.
    away = try c.decode(CardTeam.self, forKey: Field("away"))
    home = try c.decode(CardTeam.self, forKey: Field("home"))
    id = c.text("id") ?? ""
    state = c.text("state") ?? ""
    period = c.text("period")
    clock = c.text("clock")
    url = c.text("url")
    winChance = c.percent("winChance")
  }
}

extension CardTeam {
  init(from d: Decoder) throws {
    let c = try d.container(keyedBy: Field.self)
    abbr = c.text("abbr") ?? ""
    logo = c.text("logo")
    color = c.text("color")
    score = c.whole("score")
  }
}

extension CardLine {
  init(from d: Decoder) throws {
    let c = try d.container(keyedBy: Field.self)
    text = try c.decode(String.self, forKey: Field("text"))
    moment = c.get("moment") ?? false
    scored = c.text("scored")
  }
}

extension CardStake {
  init(from d: Decoder) throws {
    let c = try d.container(keyedBy: Field.self)
    name = try c.decode(String.self, forKey: Field("name"))
    kind = c.text("kind") ?? ""
    versus = c.text("versus")
    mine = c.text("mine")
    theirs = c.text("theirs")
    value = c.text("value")
    url = c.text("url")
    legs = c.list("legs")
    moreLegs = max(0, c.whole("moreLegs") ?? 0)
    starters = c.list("starters")
  }
}

extension CardLeg {
  init(from d: Decoder) throws {
    let c = try d.container(keyedBy: Field.self)
    name = try c.decode(String.self, forKey: Field("name"))
    stat = c.text("stat")
    now = c.whole("now")
    target = c.whole("target")
    chance = c.percent("chance")
    state = c.text("state") ?? ""
  }
}

extension CardStarter {
  init(from d: Decoder) throws {
    let c = try d.container(keyedBy: Field.self)
    name = try c.decode(String.self, forKey: Field("name"))
    line = try c.decode(String.self, forKey: Field("line"))
    points = c.text("points")
  }
}
