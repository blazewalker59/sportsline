// Development only: does with a stand-in's Live Activity pushes what iOS does with Apple's, so the card can be tried in
// the simulator against a local server. `SPORTSLINE_CARD_PUSHES` is its address, on this Mac. Never in a release build.

#if DEBUG
import ActivityKit
import Foundation

private struct Push: Decodable {
  struct Aps: Decodable {
    struct Alert: Decodable { let title: String, body: String }
    enum CodingKeys: String, CodingKey {
      case timestamp, event, attributes, alert
      case state = "content-state", stale = "stale-date", dismissal = "dismissal-date"
    }
    let timestamp: Double, event: String
    let attributes: SportslineCard?, alert: Alert?, state: CardState?
    let stale: Double?, dismissal: Double?
  }
  let n: Double, token: String, aps: Aps
}

func standIn() {
  guard let base = ProcessInfo.processInfo.environment["SPORTSLINE_CARD_PUSHES"], base.hasPrefix("http://127.0.0.1:") else { return }
  Task {
    var after = Date().timeIntervalSince1970 * 10_000
    while true {
      try? await Task.sleep(for: .milliseconds(500))
      guard let (d, _) = try? await URLSession.shared.data(from: URL(string: "\(base)/live?after=\(Int(after))")!) else { continue }
      let all: [Push]
      do { all = try JSONDecoder().decode([Push].self, from: d) } catch { NSLog("card stand-in: %@", "\(error)"); continue }
      for p in all {
        after = max(after, p.n)
        await show(p)
      }
    }
  }
}

private func show(_ p: Push) async {
  guard let state = p.aps.state else { return }
  let content = ActivityContent(state: state, staleDate: p.aps.stale.map(Date.init(timeIntervalSince1970:)))
  if p.aps.event == "start", let a = p.aps.attributes {
    do { _ = try Activity.request(attributes: a, content: content, pushType: .token) } catch { NSLog("card stand-in: %@", "\(error)") }
    return
  }
  guard let a = Activity<SportslineCard>.activities.first(where: { $0.pushToken.map(hex) == p.token }) else { return }
  let at = Date(timeIntervalSince1970: p.aps.timestamp)
  if p.aps.event == "end" {
    await a.end(content, dismissalPolicy: p.aps.dismissal.map { .after(Date(timeIntervalSince1970: $0)) } ?? .default, timestamp: at)
  } else {
    let alert = p.aps.alert.map { AlertConfiguration(title: "\($0.title)", body: "\($0.body)", sound: .default) }
    await a.update(content, alertConfiguration: alert, timestamp: at)
  }
}
#endif
