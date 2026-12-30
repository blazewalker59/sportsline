// Sign in with Apple (src/phone/door.rs): the system's own sheet, which gives this app a token our server checks with Apple.
// Nothing of it is kept or logged here.

import AuthenticationServices
import UIKit

private typealias Done = @convention(c) (Int32, UnsafePointer<CChar>?) -> Void

/// How it closed, for Rust: with an answer (JSON), closed by the person, or not at all well.
private enum How: Int32 { case signedIn = 0, cancelled = 1, failed = 2 }

@MainActor
private final class AppleSignIn: NSObject, ASAuthorizationControllerDelegate, ASAuthorizationControllerPresentationContextProviding {
  static var up: AppleSignIn?

  private let done: Done
  private let over: UIWindow

  init(over: UIWindow, done: @escaping Done) {
    (self.over, self.done) = (over, done)
  }

  /// `nonce` is the SHA-256 the server will look for in Apple's token.
  func start(_ nonce: String) {
    let ask = ASAuthorizationAppleIDProvider().createRequest()
    ask.requestedScopes = [.fullName, .email]
    ask.nonce = nonce
    let c = ASAuthorizationController(authorizationRequests: [ask])
    (c.delegate, c.presentationContextProvider) = (self, self)
    c.performRequests()
  }

  func presentationAnchor(for _: ASAuthorizationController) -> ASPresentationAnchor { over }

  func authorizationController(controller _: ASAuthorizationController, didCompleteWithAuthorization a: ASAuthorization) {
    guard let c = a.credential as? ASAuthorizationAppleIDCredential,
      let token = c.identityToken.flatMap({ String(data: $0, encoding: .utf8) }), let code = c.authorizationCode.flatMap({ String(data: $0, encoding: .utf8) })
    else { return finish(.failed) }
    var said = ["identityToken": token, "authorizationCode": code]
    // Apple says who they are the first time only.
    if let n = c.fullName?.givenName, !n.isEmpty { said["firstName"] = n }
    if let n = c.fullName?.familyName, !n.isEmpty { said["lastName"] = n }
    guard let d = try? JSONEncoder().encode(said), let json = String(data: d, encoding: .utf8) else { return finish(.failed) }
    finish(.signedIn, json)
  }

  func authorizationController(controller _: ASAuthorizationController, didCompleteWithError e: Error) {
    let code = (e as? ASAuthorizationError)?.code
    NSLog("apple sign-in: ended (%d)", code?.rawValue ?? -1)
    finish(code == .canceled ? .cancelled : .failed)
  }

  private func finish(_ how: How, _ json: String? = nil) {
    guard AppleSignIn.up === self else { return }
    AppleSignIn.up = nil
    if let json { json.withCString { done(how.rawValue, $0) } } else { done(how.rawValue, nil) }
  }
}

/// `done` is called once, on the main thread.
@_cdecl("sportsline_apple_open")
public func appleOpen(_ nonce: UnsafePointer<CChar>, _ done: @escaping @convention(c) (Int32, UnsafePointer<CChar>?) -> Void) {
  let nonce = String(cString: nonce)
  Task { @MainActor in
    let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
    guard AppleSignIn.up == nil, let over = scenes.flatMap(\.windows).first(where: { $0.rootViewController != nil }) else { return done(How.failed.rawValue, nil) }
    let s = AppleSignIn(over: over, done: done)
    AppleSignIn.up = s
    s.start(nonce)
  }
}
