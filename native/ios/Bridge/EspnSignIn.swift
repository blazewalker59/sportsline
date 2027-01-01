// ESPN's own sign-in page, in a sheet over the app (src/phone/accounts.rs). ESPN has no sign-in for other apps, so what
// its site keeps in the browser once someone is signed in is what reads their leagues: `espn_s2`, and the SWID that goes
// with it. The browser here keeps nothing: it starts empty, and all of it goes when the sheet closes. The password goes to
// ESPN alone, and nothing it keeps is ever logged.
//
// It's ESPN's Fantasy page with the sign-in its own Log In opens: an email, then a password or the code ESPN sends. Its
// older page (/login) has a form that doesn't know all of what ESPN answers now, one of them being that it wants a code,
// and closes without a word: that's only what Try again turns to. Both set `espn_s2` once the password is taken, and the
// SWID that goes with it then or a few screens later, so ESPN's page isn't left, or covered while it has a form up, until
// there's both. A form that closes with neither says so. Every SWID seen is put to ESPN with the `espn_s2`
// (`EspnProof`), and nothing waits for ever on a blank page.

import OSLog
import UIKit
import WebKit

private typealias Done = @convention(c) (UnsafePointer<CChar>?, UnsafePointer<CChar>?) -> Void

/// Where things are. A development build can have a stand-in on this Mac for all of it, for trying it with no account.
private struct Places {
  var login = URL(string: "https://www.espn.com/login")!
  /// An ordinary page that signs its visitor in.
  var home = URL(string: "https://www.espn.com/fantasy/")!
  var fans = "https://fan.api.espn.com/apis/v2/fans/"
  var games = "https://lm-api-reads.fantasy.espn.com/apis/v3/games/"

  static let now: Places = {
    #if DEBUG
    if let t = ProcessInfo.processInfo.environment["SPORTSLINE_ESPN"], t.hasPrefix("http://127.0.0.1:"), let u = URL(string: t) {
      let at = "http://127.0.0.1:\(u.port ?? 80)"
      return Places(login: u, home: URL(string: at + "/home" + (u.query.map { "?" + $0 } ?? ""))!, fans: at + "/fans/", games: at + "/games/")
    }
    #endif
    return Places()
  }()

  /// ESPN's own, or its stand-in's.
  func espns(_ host: String) -> Bool { host == "espn.com" || host.hasSuffix(".espn.com") || (host == "127.0.0.1" && login.host == host) }
}

/// Whether ESPN takes an `espn_s2` with a SWID, by asking it. Nothing about how either looks says so.
private struct EspnProof {
  enum Verdict: String {
    /// A private league opened: the two go together.
    case good
    /// There's a profile, with no private league in it to try. ESPN makes an empty one for a visitor to its Fantasy page
    /// too, so it's only worth something for a SWID that's known to be signed in.
    case profile
    /// ESPN has no fan profile for that SWID: a visitor's, or someone's who never played.
    case nobody
    /// The profile is there, but none of its leagues opens with this `espn_s2`.
    case refused
    /// ESPN didn't say.
    case unknown
  }

  private static let web: URLSession = {
    let c = URLSessionConfiguration.ephemeral
    c.httpShouldSetCookies = false
    c.httpCookieAcceptPolicy = .never
    c.timeoutIntervalForRequest = 5
    // ESPN turns away what doesn't say it's a browser.
    c.httpAdditionalHeaders = ["User-Agent": "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1"]
    return URLSession(configuration: c)
  }()

  private static func get(_ url: String, _ cookie: String?) async -> (Int, Any?) {
    guard let u = URL(string: url) else { return (0, nil) }
    var r = URLRequest(url: u)
    r.setValue("application/json", forHTTPHeaderField: "accept")
    if let cookie { r.setValue(cookie, forHTTPHeaderField: "cookie") }
    guard let (data, answer) = try? await web.data(for: r) else { return (0, nil) }
    return ((answer as? HTTPURLResponse)?.statusCode ?? 0, try? JSONSerialization.jsonObject(with: data))
  }

  /// `swid` with its braces; `s2` as the cookie has it.
  static func ask(_ swid: String, _ s2: String, _ at: Places) async -> Verdict {
    let cookie = "SWID=\(swid); espn_s2=\(s2)"
    let bare = swid.trimmingCharacters(in: CharacterSet(charactersIn: "{}"))
    var (said, profile): (Int, Any?) = (0, nil)
    for id in ["%7B\(bare)%7D", bare] {
      (said, profile) = await get("\(at.fans)\(id)?displayEvents=true&displayNow=true&context=fantasy&source=espn&lang=en&region=us", cookie)
      if said != 404 { break }
    }
    if said == 404 { return .nobody }
    if said == 401 { return .refused }
    guard said == 200 else { return .unknown }
    // The profile opens for anyone who has the SWID. A private league opens only for the two together.
    var (turned, opened) = (0, 0)
    let all = leagues(profile).prefix(3)
    for l in all {
      let url = "\(at.games)\(l)?view=mSettings"
      async let with = get(url, cookie).0
      async let without = get(url, nil).0
      let (w, o) = await (with, without)
      if w == 200, o == 401 { return .good }
      if w == 200 { opened += 1 }
      if w == 401 { turned += 1 }
    }
    if opened > 0 || all.isEmpty { return .profile }
    return turned > 0 ? .refused : .unknown
  }

  /// The leagues a fan profile lists, as the API's path to each, this year's first.
  private static func leagues(_ profile: Any?) -> [String] {
    let prefs = (profile as? [String: Any])?["preferences"] as? [[String: Any]] ?? []
    func number(_ v: Any?) -> Int? { (v as? Int) ?? (v as? String).flatMap(Int.init) }
    let found: [(Int, String)] = prefs.compactMap { p in
      guard let e = (p["metaData"] as? [String: Any])?["entry"] as? [String: Any], let season = number(e["seasonId"]),
        let game = number(e["gameId"]).flatMap({ [1: "ffl", 2: "flb", 3: "fba"][$0] }) ?? (e["abbrev"] as? String).map({ $0.lowercased() }),
        ["ffl", "flb", "fba"].contains(game),
        let id = (e["groups"] as? [[String: Any]])?.lazy.compactMap({ number($0["groupId"]) }).first
      else { return nil }
      return (season, "\(game)/seasons/\(season)/segments/0/leagues/\(id)")
    }
    return found.sorted { $0.0 > $1.0 }.map(\.1)
  }
}

@MainActor
private final class EspnSignIn: UIViewController, WKHTTPCookieStoreObserver, WKNavigationDelegate, WKUIDelegate, UIAdaptivePresentationControllerDelegate {
  static var up: UINavigationController?

  /// `asking`: the form went with nobody signed in, and what to do is up to them. ESPN's page is still there, watched.
  private enum Stage { case signingIn, finishing, asking, failed }

  /// ESPN's sign-in as its own pages have it, and its older page.
  private enum Way: Int { case current = 1, older = 2 }

  /// Why it didn't work: the first letter of the code it shows.
  private enum Why: String {
    case page = "P" // ESPN's page didn't load, or stayed empty
    case left = "L" // ESPN's form went, with no `espn_s2`
    case nobody = "N" // an `espn_s2`, and no SWID to go with it
    case refused = "R" // ESPN turned the two down
  }

  private let done: Done
  private let at = Places.now
  private var answered = false
  private var web: WKWebView!
  private let bar = UIProgressView(progressViewStyle: .bar)
  private let trouble = UIStackView()
  private let troubleWords = UILabel()
  private let troubleCode = UILabel()
  private var signedKey: UIButton!
  private let cover = UIStackView()
  private let coverWords = UILabel()
  private var watch: NSKeyValueObservation?
  private var clock: Timer?

  private var stage = Stage.signingIn
  private var way = Way.current
  private var triedOlder = false
  /// Goes up with each try, so a late answer from the last one is nobody's.
  private var turn = 0
  private var began = Date()
  private var stageAt = Date()
  /// Since when there's been no form.
  private var emptySince: Date?
  /// ESPN's form has been on the screen.
  private var shown = false
  private var wentHome = false
  private var (asking, askingPage) = (false, false)
  private var askedPage = Date.distantPast
  private var s2: String?
  /// Every SWID seen, with its braces, and what ESPN said of it.
  private var seen: [String: EspnProof.Verdict?] = [:]
  /// The ones only someone signed in has.
  private var signedIn: Set<String> = []
  private var fromGuest = false
  /// What happened, for the code's details: steps, places and counts, and never a value.
  private var steps: [String] = []
  private static let log = Logger(subsystem: "dev.sportsline.phone", category: "espn-sign-in")

  /// How long a form is waited for, how long it's gone before they're asked, and how long a finish takes.
  private static let (emptyFor, goneFor, finishFor): (TimeInterval, TimeInterval, TimeInterval) = (15, 4, 16)

  init(done: @escaping Done) {
    self.done = done
    super.init(nibName: nil, bundle: nil)
  }

  required init?(coder: NSCoder) { nil }

  override func viewDidLoad() {
    super.viewDidLoad()
    title = "ESPN"
    view.backgroundColor = .systemBackground
    navigationItem.leftBarButtonItem = UIBarButtonItem(systemItem: .cancel, primaryAction: UIAction { [weak self] _ in self?.finish(nil) })
    bar.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(bar)
    layCover()
    layTrouble()
    view.bringSubviewToFront(bar)
    let g = view.safeAreaLayoutGuide
    NSLayoutConstraint.activate([
      bar.topAnchor.constraint(equalTo: g.topAnchor), bar.leadingAnchor.constraint(equalTo: g.leadingAnchor), bar.trailingAnchor.constraint(equalTo: g.trailingAnchor),
    ])
    #if DEBUG
    if ProcessInfo.processInfo.environment["SPORTSLINE_ESPN_OLDER"] != nil { way = .older }
    #endif
    start(way)
  }

  /// From the beginning, in a browser with nothing in it.
  private func start(_ by: Way) {
    way = by
    turn += 1
    (stage, began, stageAt, emptySince) = (.signingIn, Date(), Date(), nil)
    (shown, wentHome, asking, askingPage, fromGuest, s2) = (false, false, false, false, false, nil)
    (seen, signedIn, steps) = ([:], [], [])
    close()

    let c = WKWebViewConfiguration()
    c.websiteDataStore = .nonPersistent()
    #if DEBUG
    // ESPN's real page with its answers made up here, for a simulator with no account.
    if let f = ProcessInfo.processInfo.environment["SPORTSLINE_ESPN_SCRIPT"], let js = try? String(contentsOfFile: f, encoding: .utf8) {
      c.userContentController.addUserScript(WKUserScript(source: js, injectionTime: .atDocumentStart, forMainFrameOnly: false))
    }
    #endif
    // As Safari says it: some sign-in pages turn away a browser they can't name.
    let v = ProcessInfo.processInfo.operatingSystemVersion
    c.applicationNameForUserAgent = "Version/\(v.majorVersion).\(v.minorVersion) Mobile/15E148 Safari/604.1"
    web = WKWebView(frame: .zero, configuration: c)
    web.navigationDelegate = self
    web.uiDelegate = self
    web.allowsBackForwardNavigationGestures = true
    web.translatesAutoresizingMaskIntoConstraints = false
    view.insertSubview(web, at: 0)
    let g = view.safeAreaLayoutGuide
    NSLayoutConstraint.activate([
      web.topAnchor.constraint(equalTo: g.topAnchor), web.bottomAnchor.constraint(equalTo: view.bottomAnchor),
      web.leadingAnchor.constraint(equalTo: g.leadingAnchor), web.trailingAnchor.constraint(equalTo: g.trailingAnchor),
    ])
    watch = web.observe(\.estimatedProgress) { [weak self] w, _ in
      MainActor.assumeIsolated {
        guard let self else { return }
        self.bar.progress = Float(w.estimatedProgress)
        self.bar.isHidden = w.estimatedProgress >= 1 || self.stage != .signingIn
      }
    }
    web.configuration.websiteDataStore.httpCookieStore.add(self)
    say("Opening ESPN…")
    note(way == .current ? "ESPN's sign-in" : "ESPN's older sign-in")
    web.load(URLRequest(url: way == .current ? at.home : at.login, timeoutInterval: 30))
    // The store doesn't tell of every cookie a page sets itself, so it's asked as well.
    clock = Timer.scheduledTimer(withTimeInterval: 0.4, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.tick() } }
  }

  private func close() {
    clock?.invalidate()
    (clock, watch) = (nil, nil)
    guard let web else { return }
    web.configuration.websiteDataStore.httpCookieStore.remove(self)
    web.navigationDelegate = nil
    web.uiDelegate = nil
    web.stopLoading()
    web.removeFromSuperview()
  }

  private func note(_ what: String) {
    let line = String(format: "%.1f ", Date().timeIntervalSince(began)) + what
    if steps.count < 40 { steps.append(line) }
    Self.log.info("\(line, privacy: .public)")
  }

  // ---------------------------------------------------------------- What's over the page

  private func middle(_ s: UIStackView) {
    s.axis = .vertical
    s.alignment = .center
    s.spacing = 20
    s.translatesAutoresizingMaskIntoConstraints = false
    s.isLayoutMarginsRelativeArrangement = true
  }

  private func words(_ l: UILabel, _ style: UIFont.TextStyle, _ color: UIColor) {
    l.font = .preferredFont(forTextStyle: style)
    l.adjustsFontForContentSizeCategory = true
    l.textColor = color
    l.numberOfLines = 0
    l.textAlignment = .center
  }

  /// `inner` in the middle of a sheet of its own, which hides the page.
  private func lay(_ inner: UIStackView) {
    let back = UIScrollView()
    back.backgroundColor = .systemBackground
    back.translatesAutoresizingMaskIntoConstraints = false
    back.addSubview(inner)
    view.addSubview(back)
    let g = view.safeAreaLayoutGuide
    NSLayoutConstraint.activate([
      back.topAnchor.constraint(equalTo: g.topAnchor), back.bottomAnchor.constraint(equalTo: view.bottomAnchor),
      back.leadingAnchor.constraint(equalTo: view.leadingAnchor), back.trailingAnchor.constraint(equalTo: view.trailingAnchor),
      inner.topAnchor.constraint(greaterThanOrEqualTo: back.contentLayoutGuide.topAnchor, constant: 24),
      inner.bottomAnchor.constraint(lessThanOrEqualTo: back.contentLayoutGuide.bottomAnchor, constant: -24),
      inner.centerYAnchor.constraint(equalTo: back.contentLayoutGuide.centerYAnchor),
      back.contentLayoutGuide.heightAnchor.constraint(greaterThanOrEqualTo: back.frameLayoutGuide.heightAnchor),
      back.contentLayoutGuide.widthAnchor.constraint(equalTo: back.frameLayoutGuide.widthAnchor),
      inner.leadingAnchor.constraint(equalTo: back.contentLayoutGuide.leadingAnchor, constant: 32),
      inner.trailingAnchor.constraint(equalTo: back.contentLayoutGuide.trailingAnchor, constant: -32),
    ])
  }

  private func layCover() {
    middle(cover)
    words(coverWords, .headline, .label)
    let wheel = UIActivityIndicatorView(style: .large)
    wheel.startAnimating()
    cover.addArrangedSubview(wheel)
    cover.addArrangedSubview(coverWords)
    lay(cover)
  }

  private func layTrouble() {
    middle(trouble)
    words(troubleWords, .body, .label)
    words(troubleCode, .footnote, .secondaryLabel)
    var look = UIButton.Configuration.filled()
    look.title = "Try again"
    look.cornerStyle = .capsule
    look.baseBackgroundColor = .label
    look.baseForegroundColor = .systemBackground
    let again = UIButton(configuration: look, primaryAction: UIAction { [weak self] _ in self?.again() })
    var quiet = UIButton.Configuration.plain()
    quiet.baseForegroundColor = .label
    quiet.title = "I’ve signed in"
    signedKey = UIButton(configuration: quiet, primaryAction: UIAction { [weak self] _ in self?.theySay() })
    quiet.title = "Copy details"
    let copy = UIButton(configuration: quiet, primaryAction: UIAction { [weak self] a in
      guard let self else { return }
      UIPasteboard.general.string = ([self.troubleCode.text ?? ""] + self.steps).joined(separator: "\n")
      (a.sender as? UIButton)?.configuration?.title = "Copied"
    })
    for v in [troubleWords, again, signedKey!, troubleCode, copy] { trouble.addArrangedSubview(v) }
    lay(trouble)
  }

  /// The cover, with its words; nil takes it away.
  private func say(_ what: String?) {
    let was = cover.superview!.isHidden ? nil : coverWords.text
    cover.superview!.isHidden = what == nil
    trouble.superview!.isHidden = true
    trouble.isHidden = false
    guard let what, what != was else { return }
    coverWords.text = what
    UIAccessibility.post(notification: .announcement, argument: what)
  }

  /// The other way in, as this one didn't get there.
  private func again() {
    triedOlder = true
    start(way == .current ? .older : .current)
  }

  /// They say they're signed in: an ordinary ESPN page knows, if they are.
  private func theySay() {
    guard stage == .asking else { return }
    note("they say they've signed in")
    (stage, stageAt, wentHome) = (.finishing, Date(), false)
    say("Checking with ESPN…")
    goHome()
  }

  private func fail(_ why: Why) {
    guard !answered, stage != .failed, stage != .asking else { return }
    // With the form gone and nobody signed in, ESPN's page stays: it may still come to something.
    stage = why == .left ? .asking : .failed
    bar.isHidden = true
    view.endEditing(true)
    troubleWords.text = switch why {
    case .page: "ESPN’s page didn’t load. Check your connection."
    case .left: "ESPN closed its sign-in, and you aren’t signed in yet. Try again opens ESPN’s other sign-in."
    case .nobody: "You signed in, but ESPN didn’t say which account is yours."
    case .refused: "ESPN turned that sign-in down."
    }
    // The letter and which way in; whether there was an `espn_s2`; SWIDs seen, and of those signed in; whether ESPN's page
    // named its visitor; how many ESPN had nobody for, turned down and didn't answer on; and the seconds it took.
    func n(_ v: EspnProof.Verdict) -> Int { seen.values.filter { $0 == v }.count }
    let code = "\(why.rawValue)\(way.rawValue)-\(s2 == nil ? 0 : 1)\(seen.count)\(signedIn.count)\(fromGuest ? 1 : 0)-\(n(.nobody))\(n(.refused))\(n(.unknown))-\(Int(Date().timeIntervalSince(began)))"
    note("failed \(code)")
    troubleCode.text = "Code \(code)"
    signedKey.isHidden = stage != .asking
    cover.superview!.isHidden = true
    trouble.superview!.isHidden = false
    if stage == .failed { close() }
    UIAccessibility.post(notification: .screenChanged, argument: troubleWords)
    #if DEBUG
    // A simulator has nobody to tap.
    if let tap = ProcessInfo.processInfo.environment["SPORTSLINE_ESPN_TAP"], !tapped {
      tapped = true
      DispatchQueue.main.asyncAfter(deadline: .now() + 2) { tap == "again" ? self.again() : self.theySay() }
    }
    #endif
  }

  #if DEBUG
  private var tapped = false
  #endif

  // ---------------------------------------------------------------- What it waits for

  nonisolated func cookiesDidChange(in store: WKHTTPCookieStore) { Task { @MainActor in self.look() } }

  private func tick() {
    guard !answered, stage != .failed else { return }
    look()
    watchForm()
    if stage == .finishing { askPage() }
    guard stage == .finishing else { return }
    let been = Date().timeIntervalSince(stageAt)
    // The page they signed in on has had its moment to finish by itself.
    if been > 2.5 { goHome() }
    if been > Self.finishFor { runOut() }
  }

  /// Is ESPN's form up? On its Fantasy page this opens it too, once the page can. What the page says happened comes back
  /// with it: its events' names, and its codes for what went wrong.
  private func watchForm() {
    let mine = turn
    let js = """
      const up = (older && !!document.body && !!document.body.innerText.trim()) || [...document.querySelectorAll('iframe')].some(f => { const r = f.getBoundingClientRect(); return r.width > 150 && r.height > 150 && getComputedStyle(f).visibility !== 'hidden' && (older || /^(oneid|disneyid)-iframe$/.test(f.id)) })
      const me = window.__sl ||= { said: [], opened: 0, at: 0, since: 0, ready: 0, shown: false }, d = window.did, now = Date.now()
      if (d && !me.since) {
        me.since = now
        for (const e of ['init', 'login', 'close', 'create', 'error', 'reauth']) try { d.on(e, x => { let c = ''; try { c = (JSON.stringify(x).match(/"(?:error_codes?|code)":"([A-Z_]{3,60})"/) || [])[1] || '' } catch {} if (e === 'init') me.ready = Date.now(); me.said.push(e + (c && ' ' + c)) }) } catch {}
      }
      if (open && d && !up && !me.shown && me.opened < 4 && ((me.ready && now - me.ready > 200) || now - me.since > 2500) && now - me.at > 3000) {
        me.opened++; me.at = now
        try { const p = (d.launchIdentityFlow || d.launchLogin).call(d); p && p.catch && p.catch(() => me.said.push('not opened')) } catch { me.said.push('not opened') }
      }
      if (up) me.shown = true
      return [up, me.said.splice(0).join(',')]
      """
    let (older, open) = (way == .older, way == .current && stage == .signingIn && !shown)
    web.evaluateJavaScript("(() => { const older = \(older), open = \(open)\n\(js) })()") { [weak self] r, _ in
      MainActor.assumeIsolated {
        guard let self, mine == self.turn, !self.answered else { return }
        let all = r as? [Any]
        if let said = all?.last as? String, !said.isEmpty { self.note("ESPN's page: \(said.prefix(120))") }
        // While one page gives way to the next there's no saying.
        if let up = all?.first as? Bool { self.form(up) }
      }
    }
  }

  private func form(_ up: Bool) {
    guard stage == .signingIn || stage == .asking else { return }
    if up {
      if emptySince != nil || !shown { note("form up") }
      (shown, emptySince, stage) = (true, nil, .signingIn)
      return say(nil)
    }
    if emptySince == nil {
      emptySince = Date()
      note(shown ? "form gone" : "no form yet")
    }
    guard stage == .signingIn, let since = emptySince else { return }
    let been = Date().timeIntervalSince(since)
    if shown {
      // Gone for a moment isn't done: one form gives way to the next.
      guard been > 0.6 else { return }
      say("Finishing sign-in…")
      if s2 != nil { finishing("form gone") } else if been > Self.goneFor { fail(.left) }
    } else {
      say("Opening ESPN…")
      // Signed in by something this doesn't know for a form.
      if s2 != nil, been > 3 { return finishing("espn_s2, no form") }
      guard been > Self.emptyFor else { return }
      // No form at all: the other way in, before giving up.
      if way == .current, !triedOlder { again() } else { fail(.page) }
    }
  }

  private func look() {
    let mine = turn
    web.configuration.websiteDataStore.httpCookieStore.getAllCookies { [weak self] all in
      MainActor.assumeIsolated {
        guard let self, mine == self.turn, !self.answered, self.stage != .failed else { return }
        for c in all {
          let host = c.domain.hasPrefix(".") ? String(c.domain.dropFirst()) : c.domain
          guard self.at.espns(host) || host == "go.com" || host.hasSuffix(".go.com") else { continue }
          if c.name == "espn_s2", self.at.espns(host), c.value.count > 20, self.s2 != c.value {
            self.note("espn_s2 \(self.s2 == nil ? "set" : "changed") on \(host)")
            self.s2 = c.value
            self.seen = self.seen.mapValues { _ in nil }
          } else if c.name == "SWID" {
            let v = c.value.removingPercentEncoding ?? c.value
            self.saw(v, v.hasPrefix("{"), "SWID on \(host)")
          } else if c.name == "espnAuth" || c.name.hasSuffix(".token") {
            self.ids(in: c.value).forEach { self.saw($0, true, "\(c.name == "espnAuth" ? "espnAuth" : "token") on \(host)") }
          }
        }
        if self.s2 != nil, self.stage == .asking { self.finishing("espn_s2, late") }
        self.prove()
      }
    }
  }

  /// The ids in braces in what ESPN keeps, some of it in base 64.
  private func ids(in kept: String) -> [String] {
    var text = kept.removingPercentEncoding ?? kept
    for part in text.split(whereSeparator: { "|.= \"".contains($0) }) where part.count > 40 {
      var p = part.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
      p += String(repeating: "=", count: (4 - p.count % 4) % 4)
      if let d = Data(base64Encoded: p), let s = String(data: d, encoding: .utf8) { text += " " + s }
    }
    return text.matches(of: #/\{[0-9A-Fa-f-]{36}\}/#).map { String($0.output) }
  }

  private func saw(_ id: String, _ theirs: Bool, _ place: String) {
    let bare = id.trimmingCharacters(in: CharacterSet(charactersIn: "{}")).uppercased()
    guard UUID(uuidString: bare) != nil else { return }
    let swid = "{\(bare)}"
    if seen[swid] == nil {
      seen.updateValue(nil, forKey: swid)
      note("id \(seen.count)\(theirs ? " signed in" : " visitor"): \(place)")
    }
    if theirs, signedIn.insert(swid).inserted { note("signed-in id: \(place)") }
  }

  /// ESPN's page knows who it signed in, whatever its cookies say.
  private func askPage() {
    guard !askingPage, Date().timeIntervalSince(askedPage) > 1.5 else { return }
    (askingPage, askedPage) = (true, Date())
    let mine = turn
    let js = """
      try { const d = window.did || (window.DisneyID && window.DisneyID.get && window.DisneyID.get()); if (!d || !d.getGuest) return null
      const g = await Promise.race([d.getGuest(), new Promise(r => setTimeout(() => r(null), 2000))])
      return (g && ((g.profile && g.profile.swid) || (g.token && g.token.swid))) || null } catch { return null }
      """
    web.callAsyncJavaScript(js, arguments: [:], in: nil, in: .page) { [weak self] r in
      MainActor.assumeIsolated {
        guard let self, mine == self.turn else { return }
        self.askingPage = false
        guard case .success(let v) = r, let id = v as? String else { return }
        self.fromGuest = true
        self.saw(id, true, "ESPN's page")
        self.prove()
      }
    }
  }

  private func finishing(_ why: String) {
    guard stage == .signingIn || stage == .asking, !answered else { return }
    (stage, stageAt) = (.finishing, Date())
    note("finishing: \(why)")
    view.endEditing(true)
    bar.isHidden = true
    say("Finishing sign-in…")
  }

  private func goHome() {
    guard !wentHome, stage == .finishing else { return }
    wentHome = true
    note("opening ESPN's Fantasy page")
    web.load(URLRequest(url: at.home, timeoutInterval: 12))
  }

  /// Puts the SWIDs seen to ESPN, one at a time, the signed-in ones first.
  private func prove() {
    guard stage != .failed, !asking, !answered, let s2 else { return }
    let next = seen.filter { $0.value == nil }.keys
    // A visitor's is only worth asking about once ESPN has done all it's going to.
    let last = stage == .finishing && Date().timeIntervalSince(stageAt) > 5
    guard let swid = next.first(where: signedIn.contains) ?? (last ? next.first : nil) else { return }
    asking = true
    let mine = turn
    Task {
      let said = await EspnProof.ask(swid, s2, at)
      guard mine == turn, !answered, stage != .failed else { return }
      asking = false
      // Another `espn_s2` came meanwhile: that answer was about the last one.
      guard self.s2 == s2 else { return prove() }
      seen[swid] = .some(said)
      note("\(signedIn.contains(swid) ? "signed-in" : "visitor") id: \(said.rawValue)")
      if said == .good || (said == .profile && signedIn.contains(swid)) { finish((swid, s2)) } else { prove() }
    }
  }

  /// Out of time. Someone signed in whom ESPN has no profile for, or couldn't say, still goes to the server, which asks
  /// again and has the words for it.
  private func runOut() {
    guard let s2 else { return fail(.left) }
    let left = signedIn.filter { seen[$0] != .some(.refused) }
    if let swid = left.first { return finish((swid, s2)) }
    fail(seen.values.contains(.refused) ? .refused : .nobody)
  }

  private func finish(_ got: (String, String)?) {
    guard !answered else { return }
    answered = true
    note(got == nil ? "closed" : "done")
    close()
    EspnSignIn.up = nil
    navigationController?.dismiss(animated: true)
    if let (swid, s2) = got { swid.withCString { a in s2.withCString { b in done(a, b) } } } else { done(nil, nil) }
  }

  func cancel() { finish(nil) }

  func presentationControllerDidDismiss(_: UIPresentationController) { finish(nil) }

  // ---------------------------------------------------------------- The page

  func webView(_: WKWebView, didFailProvisionalNavigation _: WKNavigation!, withError e: Error) {
    // One page giving way to the next isn't a failure.
    if (e as NSError).code == NSURLErrorCancelled || (e as NSError).domain == "WebKitErrorDomain" { return }
    note("page didn't load: \((e as NSError).code)")
    // Once there's been a form, there's a clock: it may have left all that's needed.
    if stage == .signingIn, !shown { fail(.page) }
  }

  func webViewWebContentProcessDidTerminate(_ w: WKWebView) {
    note("page restarted")
    w.reload()
  }

  func webView(_: WKWebView, decidePolicyFor a: WKNavigationAction) async -> WKNavigationActionPolicy {
    // Web pages only: nothing here opens ESPN's app or the App Store in place of the sign-in.
    guard let u = a.request.url, let s = u.scheme?.lowercased() else { return .cancel }
    let (host, main) = (u.host?.lowercased() ?? "", a.targetFrame?.isMainFrame != false)
    if main { note("to \(s)://\(host.isEmpty ? "-" : host)") }
    // Signed in or not, ESPN's older page then goes to its front page, by http. By then it has set all it's going to.
    if main, s == "http", at.espns(host), host != "127.0.0.1" || u.path == "/" {
      note("stayed")
      return .cancel
    }
    guard ["https", "about", "blob", "data"].contains(s) || (s == "http" && at.espns(host)) else { return .cancel }
    // This is for signing in, not a browser: a link that leaves ESPN and Disney opens in Safari. What the page does by itself
    // is left alone, as signing in may go by way of another site.
    if a.navigationType == .linkActivated, main, !host.isEmpty, !at.espns(host), !["go.com", "disney.com"].contains(where: { host == $0 || host.hasSuffix("." + $0) }) {
      await UIApplication.shared.open(u)
      return .cancel
    }
    return .allow
  }

  /// A page that would open another window opens it here; not while it's behind the cover.
  func webView(_ w: WKWebView, createWebViewWith _: WKWebViewConfiguration, for a: WKNavigationAction, windowFeatures _: WKWindowFeatures) -> WKWebView? {
    if stage == .signingIn {
      note("another window")
      w.load(a.request)
    }
    return nil
  }

  func webViewDidClose(_: WKWebView) { note("page closed itself") }
}

@MainActor
private func top() -> UIViewController? {
  let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
  var c = scenes.flatMap(\.windows).first { $0.rootViewController != nil }?.rootViewController
  while let next = c?.presentedViewController { c = next }
  return c
}

/// `done` is called once: with `SWID` and `espn_s2`, or two nils when it was closed.
@_cdecl("sportsline_espn_open")
public func espnOpen(_ done: @escaping @convention(c) (UnsafePointer<CChar>?, UnsafePointer<CChar>?) -> Void) {
  Task { @MainActor in
    guard EspnSignIn.up == nil, let over = top() else { return done(nil, nil) }
    let page = EspnSignIn(done: done)
    let nav = UINavigationController(rootViewController: page)
    nav.modalPresentationStyle = .pageSheet
    nav.presentationController?.delegate = page
    EspnSignIn.up = nav
    over.present(nav, animated: true)
  }
}

@_cdecl("sportsline_espn_close")
public func espnClose() {
  Task { @MainActor in (EspnSignIn.up?.viewControllers.first as? EspnSignIn)?.cancel() }
}
