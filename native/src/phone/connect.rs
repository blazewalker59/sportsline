//! The iPhone's sign-in without its screen (docs/design/iphone.md, "Sign-in"; the server's side is
//! src/lib/native/connect.ts): one attempt's secrets, the page it opens, what comes back from it,
//! and trading the one-use code for this phone's token (PKCE, RFC 7636).

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::auth::{SignInError, encode, query_params};
use crate::{api, log};

/// The host and path iOS hands only to the app sportsline.dev names.
pub const LINK_HOST: &str = "sportsline.dev";
pub const LINK_PATH: &str = "/native/connect/done";
pub const SCHEME: &str = "sportsline";

/// How the sheet gives the app its answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// Our own web address: no other app can receive it.
    Link,
    /// The app's scheme: local servers, and where iOS can't confirm the link.
    Scheme,
}

impl Way {
    /// The first to try for the server at `base`: only the released one answers at our address.
    pub fn first(base: &str) -> Way {
        if base == crate::config::PRODUCTION_URL { Way::Link } else { Way::Scheme }
    }

    pub fn redirect(self) -> String {
        match self {
            Way::Link => format!("https://{LINK_HOST}{LINK_PATH}"),
            Way::Scheme => format!("{SCHEME}://native/callback"),
        }
    }
}

/// One try at signing in. Its secrets live only here, and go with it: no `Debug`, never logged.
pub struct Attempt {
    /// Which try this is, so an answer to an earlier sheet is ignored.
    pub id: u64,
    pub way: Way,
    state: String,
    verifier: String,
}

/// 32 random bytes, base64url: 43 characters.
pub(super) fn secret() -> Result<String, String> {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).map_err(|e| e.to_string())?;
    Ok(URL_SAFE_NO_PAD.encode(b))
}

impl Attempt {
    pub fn new(way: Way) -> Result<Attempt, String> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Ok(Attempt { id: NEXT.fetch_add(1, Ordering::Relaxed), way, state: secret()?, verifier: secret()? })
    }

    /// The page the sheet opens. It carries the verifier's hash, never the verifier.
    pub fn url(&self, base: &str, device: &str) -> String {
        let challenge = URL_SAFE_NO_PAD.encode(ring::digest::digest(&ring::digest::SHA256, self.verifier.as_bytes()));
        format!(
            "{}/native/connect?redirect={}&state={}&code_challenge={challenge}&code_challenge_method=S256&name={}",
            base.trim_end_matches('/'),
            encode(&self.way.redirect()),
            self.state,
            encode(device)
        )
    }

    /// The code in the address the sheet came back with, if it's the answer to this attempt. A refusal's
    /// reason is logged, never what was in the address.
    pub fn code(&self, url: &str) -> Result<String, SignInError> {
        let refuse = |why: &str| {
            log::warn("auth", format!("sign-in came back by {:?}, refused: {why}", self.way));
            SignInError::NoToken
        };
        // Google's own redirect ends in `#`, and WebKit carries a fragment over every redirect after it, on to
        // this address. It's no part of the answer.
        let url = url.split_once('#').map_or(url, |(before, _)| before);
        let rest = url.strip_prefix(&self.way.redirect()).ok_or_else(|| refuse("another address"))?;
        let query = rest.strip_prefix('?').ok_or_else(|| refuse(if rest.is_empty() { "no query" } else { "another path" }))?;
        // One of each, so nothing can be read two ways.
        let one = |key: &str| {
            let mut all = query_params(query, key);
            match (all.next(), all.next()) {
                (Some(v), None) => Ok(v),
                (None, _) => Err("missing"),
                _ => Err("given twice"),
            }
        };
        let state = one("state").map_err(|e| refuse(&format!("state {e}")))?;
        if state != self.state {
            return Err(refuse("state doesn't match"));
        }
        if let Ok(e) = one("error") {
            return Err(if e == "access_denied" { SignInError::Denied } else { SignInError::Server(e) });
        }
        let code = one("code").map_err(|e| refuse(&format!("code {e}")))?;
        if code.len() != 43 || !code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            return Err(refuse("code malformed"));
        }
        Ok(code)
    }

    /// Trade the code for this phone's token. Never sent twice: the server spends the code on the
    /// first try, whatever became of it. Blocks.
    pub fn redeem(self, base: &str, code: &str) -> Result<String, String> {
        const AGAIN: &str = "That sign-in didn't finish. Start again.";
        // A redirect would send the code and its verifier somewhere else.
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).redirects(0).user_agent(api::user_agent()).build();
        let body = serde_json::json!({ "code": code, "code_verifier": self.verifier, "state": self.state });
        let mut waits = [1, 2].into_iter();
        let sent = loop {
            let sent = agent
                .post(&format!("{}/native/connect/token", base.trim_end_matches('/')))
                .set("Content-Type", "application/json")
                .send_string(&body.to_string());
            // Not connected, so nothing was sent and the code is unspent: a phone's first try after the
            // sheet closes can find the network still waking.
            match &sent {
                Err(ureq::Error::Transport(e)) if matches!(e.kind(), ureq::ErrorKind::Dns | ureq::ErrorKind::ConnectionFailed) => {
                    let Some(s) = waits.next() else { break sent };
                    std::thread::sleep(Duration::from_secs(s));
                }
                _ => break sent,
            }
        };
        let (status, text) = match sent {
            Ok(r) | Err(ureq::Error::Status(_, r)) => (r.status(), r.into_string().unwrap_or_default()),
            Err(ureq::Error::Transport(e)) => {
                log::warn("auth", format!("no answer to the sign-in code: {:?}", e.kind()));
                return Err("Couldn't reach Sportsline to finish signing in. Check your connection and start again.".into());
            }
        };
        let answer: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        if status == 200
            && let Some(t) = answer["token"].as_str().filter(|t| t.starts_with("sl_"))
        {
            return Ok(t.to_string());
        }
        log::warn("auth", format!("sign-in code refused: {status} {}", answer["error"]["code"].as_str().unwrap_or("?")));
        // The server's words for the Viewer: a spent or expired code, or too many tries.
        Err(match status {
            400 | 429 => answer["error"]["message"].as_str().unwrap_or(AGAIN).to_string(),
            _ => AGAIN.into(),
        })
    }
}

/// How the sheet closed.
#[derive(Debug, PartialEq)]
pub enum Closed {
    /// With an address for the app.
    Url(String),
    /// By the Viewer.
    Cancelled,
    /// iOS can't confirm sportsline.dev names this app, so it wouldn't open.
    NoLink,
    Failed(String),
}

/// What an `ASWebAuthenticationSession` error means. A cancel and an unconfirmed link share code
/// 1; only the second comes with a reason.
pub fn closed(code: isize, reason: Option<String>) -> Closed {
    match (code, reason) {
        (1, None) => Closed::Cancelled,
        (1, Some(_)) => Closed::NoLink,
        (c, r) => Closed::Failed(r.unwrap_or_else(|| format!("error {c}"))),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::ops::Add;

    use super::*;

    const CODE: &str = "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789-_abcde";

    fn back(a: &Attempt, rest: &str) -> String {
        format!("{}?{rest}&state={}", a.way.redirect(), a.state)
    }

    #[test]
    fn the_page_gets_the_verifiers_hash_and_never_the_verifier() {
        // RFC 7636, appendix B.
        let a = Attempt { id: 1, way: Way::Scheme, state: "s".repeat(43), verifier: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into() };
        let url = a.url("http://127.0.0.1:8799/", "iPhone");
        assert_eq!(
            url,
            format!(
                "http://127.0.0.1:8799/native/connect?redirect=sportsline%3A%2F%2Fnative%2Fcallback&state={}\
                 &code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM&code_challenge_method=S256&name=iPhone",
                "s".repeat(43)
            )
        );
        assert!(!url.contains(&a.verifier));
        assert_eq!(Way::Link.redirect(), "https://sportsline.dev/native/connect/done");
    }

    #[test]
    fn only_the_released_server_answers_at_our_address() {
        assert_eq!(Way::first("https://sportsline.dev"), Way::Link);
        for base in ["http://127.0.0.1:8799", "https://sportsline.dev.example.com", "http://sportsline.dev"] {
            assert_eq!(Way::first(base), Way::Scheme);
        }
    }

    #[test]
    fn every_attempt_has_its_own_secrets() {
        let (a, b) = (Attempt::new(Way::Link).unwrap(), Attempt::new(Way::Link).unwrap());
        assert!(a.id != b.id && a.state != b.state && a.verifier != b.verifier && a.state != a.verifier);
        assert!([&a.state, &a.verifier].iter().all(|s| s.len() == 43));
        // An answer to one is nothing to the other.
        assert_eq!(b.code(&back(&a, &format!("code={CODE}"))), Err(SignInError::NoToken));
    }

    #[test]
    fn only_this_attempts_answer_gives_a_code() {
        for way in [Way::Link, Way::Scheme] {
            let a = Attempt::new(way).unwrap();
            assert_eq!(a.code(&back(&a, &format!("code={CODE}"))), Ok(CODE.to_string()));
            assert_eq!(a.code(&back(&a, "error=access_denied")), Err(SignInError::Denied));
            assert_eq!(a.code(&back(&a, "error=other")), Err(SignInError::Server("other".into())));
            let (to, s) = (way.redirect(), &a.state);
            for bad in [
                format!("{to}?code={CODE}"),
                format!("{to}?code={CODE}&state=wrong"),
                format!("{to}?code={CODE}&state={s}&state={s}"),
                format!("{to}?code={CODE}&code={CODE}&state={s}"),
                format!("{to}?state={s}"),
                format!("{to}?code=short&state={s}"),
                format!("{to}?token=sl_abcdefgh&state={s}"),
                format!("{to}/?code={CODE}&state={s}"),
                format!("{to}#code={CODE}&state={s}"),
                format!("https://example.com/native/connect/done?code={CODE}&state={s}"),
                format!("sportsline://other?code={CODE}&state={s}"),
                String::new(),
            ] {
                assert_eq!(a.code(&bad), Err(SignInError::NoToken), "{bad}");
            }
        }
    }

    /// A server that answers one request with `reply`, and gives back what it was sent.
    fn server(reply: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut got = String::new();
            let mut buf = [0u8; 4096];
            while !got.ends_with('}') {
                let n = s.read(&mut buf).unwrap();
                got.push_str(std::str::from_utf8(&buf[..n]).unwrap());
            }
            s.write_all(reply.as_bytes()).unwrap();
            // Anything more would be a second try.
            drop(s);
            l.set_nonblocking(true).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            assert!(l.accept().is_err(), "sent twice");
            got
        });
        (base, t)
    }

    fn redeem(reply: &'static str) -> (Result<String, String>, String, [String; 2]) {
        let a = Attempt::new(Way::Scheme).unwrap();
        let secrets = [a.state.clone(), a.verifier.clone()];
        let (base, t) = server(reply);
        (a.redeem(&base, CODE), t.join().unwrap(), secrets)
    }

    #[test]
    fn a_code_is_traded_once_for_the_token() {
        let (got, sent, [state, verifier]) =
            redeem("HTTP/1.1 200 OK\r\nContent-Length: 27\r\nConnection: close\r\n\r\n{\"token\":\"sl_abcdefgh1234\"}");
        assert_eq!(got, Ok("sl_abcdefgh1234".into()));
        assert!(sent.starts_with("POST /native/connect/token HTTP/1.1\r\n"));
        let body: serde_json::Value = serde_json::from_str(sent.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(body, serde_json::json!({ "code": CODE, "code_verifier": verifier, "state": state }));
    }

    #[test]
    fn a_refused_lost_or_redirected_code_starts_again() {
        let (got, ..) = redeem(
            "HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n{\"error\":{\"code\":\"invalid_code\",\"message\":\"This sign-in has expired. Start again.\"}}",
        );
        assert_eq!(got, Err("This sign-in has expired. Start again.".into()));
        let (got, ..) = redeem("");
        assert!(got.unwrap_err().contains("start again"));
        for reply in [
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 500 Oops\r\nConnection: close\r\n\r\n<html>",
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"token\":\"other\"}",
        ] {
            assert!(redeem(reply).0.unwrap_err().ends_with("Start again."));
        }
    }

    #[test]
    fn a_fragment_carried_from_google_is_no_part_of_the_answer() {
        for way in [Way::Link, Way::Scheme] {
            let a = Attempt::new(way).unwrap();
            for end in ["", "#", "#_=_", "#top", "#state=other&code=other", "&end=1", "&end=1#", "#a#b"] {
                assert_eq!(a.code(&back(&a, &format!("code={CODE}")).add(end)), Ok(CODE.into()), "{way:?} {end}");
                assert_eq!(a.code(&back(&a, "error=access_denied").add(end)), Err(SignInError::Denied), "{way:?} {end}");
            }
            // Either order, other parameters beside them, and characters written as %XX.
            let (to, s) = (way.redirect(), &a.state);
            assert_eq!(a.code(&format!("{to}?state={s}&scope=email+openid&authuser=0&code={CODE}#")), Ok(CODE.into()));
            assert_eq!(a.code(&format!("{to}?code=%41{}&state={s}#", &CODE[1..])), Ok(CODE.into()));
            // And as strict as before with one.
            for bad in [
                format!("{to}?code={CODE}&state=wrong#"),
                format!("{to}?code={CODE}&state={s}x#"),
                format!("{to}?code={CODE}&state={s}%23"),
                format!("{to}?code={CODE}#state={s}"),
                format!("{to}?state={s}#code={CODE}"),
                format!("{to}?code={CODE}&state={s}&state={s}#"),
                format!("{to}?code={CODE}&code={CODE}&state={s}#"),
                format!("{to}?code=short&state={s}#"),
                format!("{to}/?code={CODE}&state={s}#"),
                format!("https://example.com/#{to}?code={CODE}&state={s}"),
            ] {
                assert_eq!(a.code(&bad), Err(SignInError::NoToken), "{bad}");
            }
        }
    }

    #[test]
    fn a_code_never_sent_is_tried_again() {
        // Nobody listens at first.
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        drop(l);
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            let (mut s, _) = TcpListener::bind(at).unwrap().accept().unwrap();
            let _ = s.read(&mut [0u8; 4096]).unwrap();
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 27\r\nConnection: close\r\n\r\n{\"token\":\"sl_abcdefgh1234\"}").unwrap();
            std::thread::sleep(Duration::from_millis(200));
        });
        let got = Attempt::new(Way::Scheme).unwrap().redeem(&format!("http://{at}"), CODE);
        assert_eq!(got, Ok("sl_abcdefgh1234".into()));
        t.join().unwrap();
    }

    #[test]
    fn a_cancel_is_told_from_an_unconfirmed_link() {
        assert_eq!(closed(1, None), Closed::Cancelled);
        assert_eq!(closed(1, Some("not associated with domain sportsline.dev".into())), Closed::NoLink);
        assert_eq!(closed(3, None), Closed::Failed("error 3".into()));
    }
}
