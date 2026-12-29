// The app's side of the live card (docs/design/iphone.md, "The live card"). The server starts, updates and ends the
// card; the app hands over the tokens that let it, says when one is gone, and ends those that aren't the server's.
//
// iOS wakes the app for this with no window and the phone locked, so it needs nothing of the app's own state: Rust says
// at launch what the Viewer wants, and the rest is here. Tokens are never logged.

import ActivityKit
import Foundation
import Security
import UIKit

/// What the Viewer wants of it.
private enum Want: Int32 {
  /// Alerts are off, or nobody is signed in.
  case nothing = 0
  /// Alerts are on and the card is switched off: only whether there could be one, for the switch.
  case off = 1
  case on = 2
}

private struct Answer {
  let status: Int
  let body: Data
}

private struct Current: Decodable {
  var available: Bool?
  /// The server has this phone, which it does only with Alerts on.
  var on: Bool?
  var cardId: String?
  var timestamp: Double?
  var state: CardState?
  /// The Viewer's live games that `show` would put on a card now. A server from before it says nothing.
  var canShow: [String]?
  /// `show` takes any live game.
  var anyGame: Bool?
}

/// Tells Rust whether the server has cards (0, 1, or -1: not known), whether iOS allows them, whether one is up, and
/// what `show` would take: ids with commas between, "*" for any live game, or nil when not known.
private typealias Say = @convention(c) (Int32, Int32, Int32, UnsafePointer<CChar>?) -> Void

@MainActor
private final class Bridge {
  static let shared = Bridge()

  private var base = ""
  private var service = ""
  private var want = Want.nothing
  private var say: Say?
  private var canShow: String?
  private var showing = false
  private var available: Bool?
  private var startToken: String?
  /// What the server last took for this phone, since launch.
  private var sentPhone: String?
  private var sendingPhone = false
  private var again = false
  /// The update token the server last took, by card.
  private var sentCards: [String: String] = [:]
  private var watched: Set<String> = []
  private var started = false
  private let system = ActivityAuthorizationInfo()

  // ---------------------------------------------------------------- From Rust

  func start(base: String, service: String, want: Want, say: @escaping Say) {
    (self.base, self.service, self.want, self.say) = (base, service, want, say)
    guard !started else { return }
    started = true
    for a in Activity<SportslineCard>.activities { watch(a) }
    Task { for await a in Activity<SportslineCard>.activityUpdates { watch(a) } }
    Task { for await t in Activity<SportslineCard>.pushToStartTokenUpdates { startToken = hex(t); await phone() } }
    Task { for await _ in system.activityEnablementUpdates { tell(); await phone() } }
    Task { for await _ in system.frequentPushEnablementUpdates { await phone() } }
    Task { await look() }
  }

  func set(_ now: Want) {
    guard started else { return }
    // The same again: the server has this phone for Alerts since, and may take it now.
    want = now
    if now != .on { endAll() }
    Task { await look() }
  }

  func signedOut() {
    guard started else { return }
    // The server forgets this phone's part with its sign-in.
    (want, sentPhone, sentCards, available, canShow) = (.nothing, nil, [:], nil, nil)
    (registered, confirmed) = (false, nil)
    endAll()
  }

  // ---------------------------------------------------------------- This phone

  /// Asks the server what's up, and settles what's here with it.
  func look() async {
    guard started else { return }
    tell()
    guard want != .nothing else { return await phone() }
    guard let r = await send("GET", "live-activity?environment=\(environment)") else { return }
    // 404: a server from before the card.
    let now = r.status == 200 ? try? JSONDecoder().decode(Current.self, from: r.body) : nil
    guard now != nil || r.status == 404 else { return }
    available = now?.available ?? false
    heard(now)
    await phone()
    guard want == .on, let now, now.available == true else { return }
    let here = up
    if let id = now.cardId, id == confirmed, !here.contains(where: { $0.attributes.cardId == id }) {
      // Swiped away while the app wasn't running. (One the server never had a token for may still be on its way.)
      await gone(id, "dismissed")
    }
    for a in here {
      let id = a.attributes.cardId
      if id == now.cardId {
        if let s = now.state, let t = now.timestamp, let read = s.at, read > (a.content.state.at ?? 0) {
          let sent = Date(timeIntervalSince1970: t), at = Date(timeIntervalSince1970: read)
          await a.update(.init(state: s, staleDate: at.addingTimeInterval(s.games.allSatisfy(\.final) ? 1800 : 360)), alertConfiguration: nil, timestamp: sent)
        }
      } else if let t = a.pushToken {
        // Another than the server's: a new one it hasn't heard of yet, or an old one, which it says to end.
        sentCards[id] = nil
        await card(a, t)
      }
    }
  }

  /// This phone's own record on the server: made, brought up to date, or taken away.
  private func phone() async {
    if sendingPhone { again = true; return }
    sendingPhone = true
    defer { sendingPhone = false }
    repeat {
      again = false
      if want == .on && system.areActivitiesEnabled {
        guard available == true, let token = startToken ?? Activity<SportslineCard>.pushToStartToken.map(hex) else { continue }
        let frequent = system.frequentPushesEnabled
        guard sentPhone != "\(token) \(frequent)" else { continue }
        let body: [String: Any] = [
          "environment": environment, "startToken": token, "frequentUpdates": frequent,
          "ios": ProcessInfo.processInfo.operatingSystemVersion.majorVersion,
          // What this build's card can draw (the contract's section 9): 4 knows a "void" Leg.
          "revision": 4,
        ]
        registered = true
        if let r = await send("POST", "live-activity/phone", body), r.status == 200, (try? JSONDecoder().decode(Current.self, from: r.body))?.on == true { sentPhone = "\(token) \(frequent)" }
      } else if registered {
        sentPhone = nil
        if let r = await send("POST", "live-activity/phone/remove", [:]), r.status < 300 || r.status == 404 { registered = false }
      }
    } while again
  }

  /// Kept across launches: the server may hold a start token of this phone's, so taking it back is tried until it's done…
  private var registered: Bool {
    get { kept("live-card-registered") != nil }
    set { if newValue != registered { keep("live-card-registered", newValue ? "1" : nil) } }
  }
  /// …and the last card whose token it took: gone without a word, that one was swiped away.
  private var confirmed: String? {
    get { kept("live-card-confirmed") }
    set { keep("live-card-confirmed", newValue) }
  }

  private let folder = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?.appendingPathComponent("Sportsline")
  private func kept(_ name: String) -> String? { folder.flatMap { try? String(contentsOf: $0.appendingPathComponent(name), encoding: .utf8) } }
  private func keep(_ name: String, _ text: String?) {
    guard let folder else { return }
    let file = folder.appendingPathComponent(name)
    guard let text else {
      try? FileManager.default.removeItem(at: file)
      return
    }
    try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    try? Data(text.utf8).write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
  }

  private func tell() {
    let told = (Int32(available.map { $0 ? 1 : 0 } ?? -1), Int32(system.areActivitiesEnabled ? 1 : 0), Int32(up.isEmpty ? 0 : 1))
    if let canShow { canShow.withCString { say?(told.0, told.1, told.2, $0) } } else { say?(told.0, told.1, told.2, nil) }
  }

  private func heard(_ now: Current?) {
    canShow = now?.canShow.map { ($0 + (now?.anyGame == true ? ["*"] : [])).joined(separator: ",") }
    tell()
  }

  private var up: [Activity<SportslineCard>] { Activity<SportslineCard>.activities.filter { $0.activityState == .active || $0.activityState == .stale } }

  // ---------------------------------------------------------------- The Viewer asks for it

  /// How a `show` went, for Rust.
  enum Shown: Int32 { case up = 0, nothing = 1, failed = 2, tooMany = 3 }

  /// Puts the card up from here, for one swiped away or that never came. The server makes it, and only ever one: nothing
  /// is tried again by itself.
  func show(_ game: String?) async -> Shown {
    guard started, want == .on, !showing else { return .failed }
    guard up.isEmpty else { tell(); return .up }
    showing = true
    defer { showing = false }
    var body: [String: Any] = ["environment": environment]
    if let game { body["gameId"] = game }
    await phone()
    guard let r = await send("POST", "live-activity/show", body, once: true) else { return .failed }
    if r.status == 429 { return .tooMany }
    guard r.status == 200, let now = try? JSONDecoder().decode(Current.self, from: r.body) else { return .failed }
    heard(now)
    guard now.on == true else {
      sentPhone = nil // the server lost this phone: said again at the next look
      return .failed
    }
    guard let id = now.cardId, let state = now.state else { return .nothing }
    guard want == .on else { return .failed }
    if !up.contains(where: { $0.attributes.cardId == id }) {
      let from = Date(timeIntervalSince1970: state.at ?? Date().timeIntervalSince1970)
      do { _ = try Activity.request(attributes: SportslineCard(cardId: id), content: .init(state: state, staleDate: from.addingTimeInterval(360)), pushType: .token) } catch {
        NSLog("card: not shown: %@", "\(error)")
        return .failed
      }
    }
    tell()
    return .up
  }

  // ---------------------------------------------------------------- The cards

  private func watch(_ a: Activity<SportslineCard>) {
    guard watched.insert(a.id).inserted else { return }
    tell()
    if started, want != .on {
      // One started just as it was turned off.
      Task { await a.end(nil, dismissalPolicy: .immediate) }
    }
    Task { for await t in a.pushTokenUpdates { await card(a, t) } }
    Task {
      for await now in a.activityStateUpdates {
        tell()
        if now == .dismissed || now == .ended {
          if want == .on { await gone(a.attributes.cardId, now == .dismissed ? "dismissed" : "ended") }
          if now == .dismissed { break }
        }
      }
    }
  }

  private func card(_ a: Activity<SportslineCard>, _ token: Data) async {
    let id = a.attributes.cardId, token = hex(token)
    guard want == .on, sentCards[id] != token else { return }
    sentCards[id] = token
    let r = await send("POST", "live-activity/cards/\(id)", ["updateToken": token])
    if r?.status == 410 {
      await a.end(nil, dismissalPolicy: .immediate)
    } else if let r, r.status < 300 {
      // The server's own now. At a renewal the last one is still up, and would light for the same moment.
      confirmed = id
      for old in Activity<SportslineCard>.activities where old.id != a.id { await old.end(nil, dismissalPolicy: .immediate) }
    } else if (r?.status ?? 500) >= 300, sentCards[id] == token {
      sentCards[id] = nil // tried again when the app is next opened
    }
  }

  private func gone(_ id: String, _ reason: String) async {
    guard sentCards[id] != reason else { return }
    sentCards[id] = reason
    let r = await send("POST", "live-activity/cards/\(id)/remove", ["reason": reason])
    if (r?.status ?? 500) >= 500 { sentCards[id] = nil }
  }

  private func endAll() {
    for a in Activity<SportslineCard>.activities { Task { await a.end(nil, dismissalPolicy: .immediate) } }
  }

  // ---------------------------------------------------------------- The server

  /// Tried again after a while when there's no answer, for as long as iOS lets the app run. The same key each time: it's done once.
  private func send(_ method: String, _ path: String, _ body: [String: Any]? = nil, once: Bool = false) async -> Answer? {
    guard path.unicodeScalars.allSatisfy({ $0.isASCII && $0.value > 32 }), let url = URL(string: "\(base)/api/v1/\(path)") else { return nil }
    guard let signIn = signIn() else { return nil }
    let app = UIApplication.shared
    var hold = UIBackgroundTaskIdentifier.invalid
    hold = app.beginBackgroundTask { app.endBackgroundTask(hold); hold = .invalid }
    defer { if hold != .invalid { app.endBackgroundTask(hold) } }
    var q = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 15)
    q.httpMethod = method
    q.setValue("Bearer \(signIn)", forHTTPHeaderField: "Authorization")
    if let body {
      q.httpBody = try? JSONSerialization.data(withJSONObject: body)
      q.setValue("application/json", forHTTPHeaderField: "Content-Type")
      q.setValue(UUID().uuidString.lowercased(), forHTTPHeaderField: "Idempotency-Key")
    }
    for wait in once ? [0] : [1.0, 4, 10, 0] {
      if let (data, r) = try? await net.data(for: q), let status = (r as? HTTPURLResponse)?.statusCode {
        if once || (status < 500 && status != 429) {
          if status >= 300 { NSLog("card: %@ %@ answered %d", method, path.split(separator: "/").prefix(2).joined(separator: "/"), status) }
          return Answer(status: status, body: data)
        }
      }
      if wait > 0 { try? await Task.sleep(for: .seconds(wait)) }
    }
    return nil
  }

  /// No cookies, no cache: nothing of it is kept.
  private let net = URLSession(configuration: .ephemeral)

  /// The app's own sign-in. Rust keeps it readable only while the phone is unlocked; tokens come with it locked, so it's
  /// made readable from the first unlock after a restart. It stays on this phone alone.
  private func signIn() -> String? {
    #if DEBUG
    if let t = ProcessInfo.processInfo.environment["SPORTSLINE_TOKEN"], !t.isEmpty { return t }
    #endif
    let item: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrService: service]
    let wanted = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
    var found: CFTypeRef?
    let ask = item.merging([kSecReturnData: true, kSecReturnAttributes: true]) { a, _ in a }
    guard SecItemCopyMatching(ask as CFDictionary, &found) == errSecSuccess, let it = found as? [CFString: Any],
      let data = it[kSecValueData] as? Data, let token = String(data: data, encoding: .utf8), token.hasPrefix("sl_")
    else { return nil }
    if it[kSecAttrAccessible] as? String != wanted as String {
      let s = SecItemUpdate(item as CFDictionary, [kSecAttrAccessible: wanted] as CFDictionary)
      if s != errSecSuccess { NSLog("card: the sign-in stays unreadable while locked (%d)", s) }
    }
    return token
  }
}

#if DEBUG
private let environment = "sandbox"
#else
private let environment = "production"
#endif

func hex(_ d: Data) -> String { d.map { String(format: "%02x", $0) }.joined() }

// ---------------------------------------------------------------- What Rust calls (src/phone/card.rs)

@_cdecl("sportsline_card_start")
public func cardStart(_ base: UnsafePointer<CChar>, _ service: UnsafePointer<CChar>, _ want: Int32, _ say: @escaping @convention(c) (Int32, Int32, Int32, UnsafePointer<CChar>?) -> Void) {
  let (base, service) = (String(cString: base), String(cString: service))
  Task { @MainActor in
    #if DEBUG
    if await sample() { return }
    standIn()
    #endif
    Bridge.shared.start(base: base, service: service, want: Want(rawValue: want) ?? .nothing, say: say)
  }
}

@_cdecl("sportsline_card_set")
public func cardSet(_ want: Int32) { Task { @MainActor in Bridge.shared.set(Want(rawValue: want) ?? .nothing) } }

@_cdecl("sportsline_card_look")
public func cardLook() { Task { @MainActor in await Bridge.shared.look() } }

/// `game` may be nil: whatever of theirs is on. `done` has a `Shown`.
@_cdecl("sportsline_card_show")
public func cardShow(_ game: UnsafePointer<CChar>?, _ done: @escaping @convention(c) (Int32) -> Void) {
  let game = game.map { String(cString: $0) }
  Task { @MainActor in done(await Bridge.shared.show(game).rawValue) }
}

@_cdecl("sportsline_card_signed_out")
public func cardSignedOut() { Task { @MainActor in Bridge.shared.signedOut() } }

#if DEBUG
/// Development only: `SPORTSLINE_CARD` is a file with a card's state (a sample from the contract), shown at launch in
/// place of the last; with `SPORTSLINE_CARD_ID`, as the server's card of that id. `SPORTSLINE_CARD_OLD` puts it out of date as soon as iOS allows, in two minutes.
private func sample() async -> Bool {
  let env = ProcessInfo.processInfo.environment
  guard let path = env["SPORTSLINE_CARD"] else { return false }
  for a in Activity<SportslineCard>.activities { await a.end(nil, dismissalPolicy: .immediate) }
  do {
    let state = try JSONDecoder().decode(CardState.self, from: Data(contentsOf: URL(fileURLWithPath: path)))
    let stale = Date(timeIntervalSinceNow: env["SPORTSLINE_CARD_OLD"] == nil ? 3600 : 8)
    _ = try Activity.request(attributes: SportslineCard(cardId: env["SPORTSLINE_CARD_ID"] ?? "c_\(env["SPORTSLINE_CARD_LOOK"] ?? "sample")"), content: .init(state: state, staleDate: stale), pushType: env["SPORTSLINE_CARD_ID"] == nil ? nil : .token)
  } catch { NSLog("card: %@", "\(error)") }
  return env["SPORTSLINE_CARD_ID"] == nil
}
#endif
