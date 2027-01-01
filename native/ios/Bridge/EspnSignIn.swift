// ESPN's own sign-in page, in a sheet over the app (src/phone/accounts.rs). ESPN has no sign-in for other apps, so what
// its site keeps in the browser once someone is signed in (two cookies) is what reads their leagues. The browser here
// keeps nothing: it starts empty, and all of it goes when the sheet closes. The password goes to ESPN alone, and
// neither cookie is ever logged.

import UIKit
import WebKit

private typealias Done = @convention(c) (UnsafePointer<CChar>?, UnsafePointer<CChar>?) -> Void

@MainActor
private final class EspnSignIn: UIViewController, WKHTTPCookieStoreObserver, WKNavigationDelegate, WKUIDelegate, UIAdaptivePresentationControllerDelegate {
  static var up: UINavigationController?

  private let done: Done
  private var answered = false
  private var web: WKWebView!
  private let bar = UIProgressView(progressViewStyle: .bar)
  private let trouble = UIStackView()
  private var watch: NSKeyValueObservation?
  private let page: URL = {
    #if DEBUG
    // A stand-in on this Mac, for trying it with no account.
    if let t = ProcessInfo.processInfo.environment["SPORTSLINE_ESPN"], t.hasPrefix("http://127.0.0.1:"), let u = URL(string: t) { return u }
    #endif
    return URL(string: "https://www.espn.com/login")!
  }()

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

    let c = WKWebViewConfiguration()
    c.websiteDataStore = .nonPersistent()
    // As Safari says it: some sign-in pages turn away a browser they can't name.
    let v = ProcessInfo.processInfo.operatingSystemVersion
    c.applicationNameForUserAgent = "Version/\(v.majorVersion).\(v.minorVersion) Mobile/15E148 Safari/604.1"
    web = WKWebView(frame: .zero, configuration: c)
    web.navigationDelegate = self
    web.uiDelegate = self
    web.allowsBackForwardNavigationGestures = true
    web.translatesAutoresizingMaskIntoConstraints = false
    bar.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(web)
    view.addSubview(bar)
    layTrouble()
    let g = view.safeAreaLayoutGuide
    NSLayoutConstraint.activate([
      web.topAnchor.constraint(equalTo: g.topAnchor), web.bottomAnchor.constraint(equalTo: view.bottomAnchor),
      web.leadingAnchor.constraint(equalTo: g.leadingAnchor), web.trailingAnchor.constraint(equalTo: g.trailingAnchor),
      bar.topAnchor.constraint(equalTo: g.topAnchor), bar.leadingAnchor.constraint(equalTo: g.leadingAnchor), bar.trailingAnchor.constraint(equalTo: g.trailingAnchor),
      trouble.centerYAnchor.constraint(equalTo: g.centerYAnchor), trouble.leadingAnchor.constraint(equalTo: g.leadingAnchor, constant: 32),
      trouble.trailingAnchor.constraint(equalTo: g.trailingAnchor, constant: -32),
    ])
    watch = web.observe(\.estimatedProgress) { [weak self] w, _ in
      MainActor.assumeIsolated {
        self?.bar.progress = Float(w.estimatedProgress)
        self?.bar.isHidden = w.estimatedProgress >= 1
      }
    }
    web.configuration.websiteDataStore.httpCookieStore.add(self)
    load()
  }

  private func load() {
    trouble.isHidden = true
    web.isHidden = false
    web.load(URLRequest(url: page, timeoutInterval: 30))
  }

  private func layTrouble() {
    let words = UILabel()
    words.text = "ESPN’s page didn’t load. Check your connection."
    words.font = .preferredFont(forTextStyle: .body)
    words.adjustsFontForContentSizeCategory = true
    words.numberOfLines = 0
    words.textAlignment = .center
    var look = UIButton.Configuration.filled()
    look.title = "Try again"
    look.cornerStyle = .capsule
    look.baseBackgroundColor = .label
    look.baseForegroundColor = .systemBackground
    let again = UIButton(configuration: look, primaryAction: UIAction { [weak self] _ in self?.load() })
    trouble.axis = .vertical
    trouble.alignment = .center
    trouble.spacing = 20
    trouble.addArrangedSubview(words)
    trouble.addArrangedSubview(again)
    trouble.translatesAutoresizingMaskIntoConstraints = false
    trouble.isHidden = true
    view.addSubview(trouble)
  }

  // ---------------------------------------------------------------- What it waits for

  nonisolated func cookiesDidChange(in store: WKHTTPCookieStore) { Task { @MainActor in self.look() } }

  private func look() {
    web.configuration.websiteDataStore.httpCookieStore.getAllCookies { [weak self] all in
      guard let self, !self.answered else { return }
      let host = self.page.host ?? ""
      let ours = all.filter { c in
        let d = c.domain.hasPrefix(".") ? String(c.domain.dropFirst()) : c.domain
        return d == "espn.com" || d.hasSuffix(".espn.com") || (host == "127.0.0.1" && d == host)
      }
      // ESPN gives every visitor to this page a SWID, and signing in sets `espn_s2` a moment before the SWID that goes
      // with it. Theirs has braces and a visitor's hasn't: taken too soon, the two are different people's.
      let swids = ours.filter { $0.name == "SWID" }.map { $0.value.removingPercentEncoding ?? $0.value }
      guard let swid = swids.first(where: { $0.hasPrefix("{") && $0.hasSuffix("}") && $0.count > 30 }),
        let s2 = ours.first(where: { $0.name == "espn_s2" && $0.value.count > 20 })?.value
      else { return }
      // `espn_s2` goes as it is: the server decodes it.
      self.finish((swid, s2))
    }
  }

  private func finish(_ got: (String, String)?) {
    guard !answered else { return }
    answered = true
    watch = nil
    web.configuration.websiteDataStore.httpCookieStore.remove(self)
    web.stopLoading()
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
    web.isHidden = true
    trouble.isHidden = false
    bar.isHidden = true
    UIAccessibility.post(notification: .screenChanged, argument: trouble)
  }

  func webViewWebContentProcessDidTerminate(_ w: WKWebView) { w.reload() }

  func webView(_: WKWebView, decidePolicyFor a: WKNavigationAction) async -> WKNavigationActionPolicy {
    // Web pages only: nothing here opens ESPN's app or the App Store in place of the sign-in.
    guard let u = a.request.url, let s = u.scheme?.lowercased() else { return .cancel }
    guard ["https", "about", "blob", "data"].contains(s) || (s == "http" && u.host == "127.0.0.1") else { return .cancel }
    // This is for signing in, not a browser: a link that leaves ESPN and Disney opens in Safari. What the page does by itself
    // is left alone, as signing in may go by way of another site.
    if a.navigationType == .linkActivated, a.targetFrame?.isMainFrame != false, let host = u.host?.lowercased(), !Self.theirs(host) {
      await UIApplication.shared.open(u)
      return .cancel
    }
    return .allow
  }

  private static func theirs(_ host: String) -> Bool {
    host == "127.0.0.1" || ["espn.com", "go.com", "disney.com"].contains { host == $0 || host.hasSuffix("." + $0) }
  }

  /// A page that would open another window opens it here.
  func webView(_ w: WKWebView, createWebViewWith _: WKWebViewConfiguration, for a: WKNavigationAction, windowFeatures _: WKWindowFeatures) -> WKWebView? {
    w.load(a.request)
    return nil
  }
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
