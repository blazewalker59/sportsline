//! Sign in with the browser: a one-shot loopback listener on 127.0.0.1:<random port>, the system
//! browser sent to `{base}/native/connect?redirect=http://127.0.0.1:<port>/callback&state=<random>`,
//! and the server's redirect back to `/callback?token=sl_…&state=…`. The token is checked with
//! `/api/v1/viewer` (the boot's first read) and kept in the macOS Keychain
//! (`rune::credentials`), keyed by server URL.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rune::credentials::Credentials;

use crate::log;

pub const TIMEOUT: Duration = Duration::from_secs(300);

/// One Keychain item per server, so a local dev token never stands in for production.
pub fn service(base: &str) -> String {
    format!("dev.sportsline.native {}", base.trim_end_matches('/'))
}

/// The token saved for `base`, if any. Blocks (the Keychain may prompt): never on the UI thread.
pub fn saved_token(base: &str) -> Option<String> {
    match Credentials::system().read(&service(base)) {
        Ok(Some(c)) => String::from_utf8(c.secret().to_vec()).ok().filter(|t| t.starts_with("sl_")),
        Ok(None) => None,
        Err(e) => {
            log::warn("auth", format!("keychain read failed: {e:?}"));
            None
        }
    }
}

pub fn save(base: &str, token: &str) -> Result<(), String> {
    Credentials::system().write(&service(base), "token", token.as_bytes()).map_err(|e| format!("keychain: {e:?}"))
}

/// Forget the token saved for `base` (sign-out, or the server refused it).
pub fn forget(base: &str) {
    if let Err(e) = Credentials::system().delete(&service(base)) {
        log::warn("auth", format!("keychain delete failed: {e:?}"));
    }
}

/// The `state` the app checks on the way back: 32 hex characters (the server takes 8–256 of
/// `[A-Za-z0-9_.~-]`).
pub fn random_state() -> std::io::Result<String> {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Why a sign-in didn't finish.
#[derive(Debug, PartialEq)]
pub enum SignInError {
    /// The Viewer pressed Cancel (or signed in another way meanwhile).
    Cancelled,
    /// The server said `error=access_denied`: Google sign-in cancelled or refused.
    Denied,
    /// Another error from the server.
    Server(String),
    TimedOut,
    /// The callback came back without a token.
    NoToken,
    Io(String),
}

impl SignInError {
    pub fn user_message(&self) -> Option<String> {
        match self {
            SignInError::Cancelled => None,
            SignInError::Denied => Some("Sign-in was cancelled in the browser.".into()),
            SignInError::Server(e) => Some(format!("The server couldn't sign you in ({e}).")),
            SignInError::TimedOut => Some("Timed out waiting for the browser. Try again.".into()),
            SignInError::NoToken => Some("The browser came back without a sign-in. Try again.".into()),
            SignInError::Io(e) => Some(format!("Couldn't wait for the browser: {e}")),
        }
    }
}

pub(crate) fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                Ok(v) => {
                    out.push(v);
                    i += 3;
                }
                Err(_) => {
                    out.push(b'%');
                    i += 1;
                }
            },
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The page that starts the flow on the server (docs/api-v1.md, "Native sign-in"); `name` labels
/// the device token on the web's Agents page.
pub fn connect_url(base: &str, port: u16, state: &str, name: &str) -> String {
    let redirect = format!("http://127.0.0.1:{port}/callback");
    format!("{}/native/connect?redirect={}&state={}&name={}", base.trim_end_matches('/'), encode(&redirect), encode(state), encode(name))
}

/// The Mac's name as Sharing settings shows it ("Blaze's MacBook Pro"), else the host name.
pub fn device_name() -> String {
    let run = |cmd: &str, args: &[&str]| {
        std::process::Command::new(cmd)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    run("scutil", &["--get", "ComputerName"]).or_else(|| run("hostname", &[])).unwrap_or_else(|| "Mac".into())
}

/// A started sign-in: the listener is bound before the browser opens.
pub struct Pending {
    listener: TcpListener,
    pub port: u16,
    pub state: String,
    pub cancel: Arc<AtomicBool>,
}

pub fn begin() -> std::io::Result<Pending> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    Ok(Pending { listener, port, state: random_state()?, cancel: Arc::new(AtomicBool::new(false)) })
}

/// Every value `key` has in `query`, decoded.
pub(crate) fn query_params<'a>(query: &'a str, key: &'a str) -> impl Iterator<Item = String> + 'a {
    query.split('&').filter_map(move |kv| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        (k == key).then(|| decode(v))
    })
}

fn query_param(query: &str, key: &str) -> Option<String> {
    query_params(query, key).next()
}

fn respond(mut stream: TcpStream, status: &str, body: &str) {
    let html = format!(
        "<!doctype html><meta charset=utf-8><title>Sportsline</title>\
         <body style=\"font:16px system-ui;background:#111;color:#ecebe6;display:grid;place-items:center;height:90vh\">\
         <div><b style=\"font-family:ui-monospace;letter-spacing:2px\">SPORTSLINE</b><p>{body}</p></div>"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
        html.len()
    );
}

/// Wait for the browser's redirect (blocking, off the UI thread). Requests to other paths or with
/// the wrong `state` are answered and ignored; a `?error=` from the server ends the attempt.
pub fn wait(p: Pending) -> Result<String, SignInError> {
    let start = Instant::now();
    loop {
        if p.cancel.load(Ordering::Relaxed) {
            return Err(SignInError::Cancelled);
        }
        if start.elapsed() > TIMEOUT {
            return Err(SignInError::TimedOut);
        }
        let stream = match p.listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(150));
                continue;
            }
            Err(e) => return Err(SignInError::Io(e.to_string())),
        };
        stream.set_nonblocking(false).ok();
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
        let mut line = String::new();
        if BufReader::new(&stream).read_line(&mut line).is_err() {
            continue;
        }
        // "GET /callback?token=…&state=… HTTP/1.1"
        let target = line.split_whitespace().nth(1).unwrap_or("");
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if path != "/callback" {
            respond(stream, "404 Not Found", "Not here.");
            continue;
        }
        if query_param(query, "state").as_deref() != Some(p.state.as_str()) {
            respond(stream, "400 Bad Request", "This sign-in link doesn't match the app's request. Start again from the app.");
            continue;
        }
        // The server sends `error=access_denied` for a cancelled or failed Google sign-in.
        if let Some(err) = query_param(query, "error") {
            respond(stream, "200 OK", "Sign-in didn’t finish — you can close this tab and try again from the app.");
            return Err(if err == "access_denied" { SignInError::Denied } else { SignInError::Server(err) });
        }
        match query_param(query, "token").filter(|t| t.starts_with("sl_")) {
            Some(token) => {
                respond(stream, "200 OK", "Signed in — you can close this tab.");
                return Ok(token);
            }
            None => {
                respond(stream, "400 Bad Request", "No token in the callback.");
                return Err(SignInError::NoToken);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_url_encodes_the_redirect() {
        assert_eq!(
            connect_url("http://localhost:3000/", 5123, "abcdefgh", "Blaze's Mac"),
            "http://localhost:3000/native/connect?redirect=http%3A%2F%2F127.0.0.1%3A5123%2Fcallback&state=abcdefgh&name=Blaze%27s%20Mac"
        );
    }

    #[test]
    fn callback_round_trip_checks_state() {
        let p = begin().unwrap();
        let (port, state) = (p.port, p.state.clone());
        let t = std::thread::spawn(move || wait(p));
        let get = |path: String| {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut out = String::new();
            std::io::Read::read_to_string(&mut s, &mut out).ok();
            out
        };
        assert!(get("/favicon.ico".into()).starts_with("HTTP/1.1 404"));
        assert!(get("/callback?token=sl_x&state=wrong".into()).starts_with("HTTP/1.1 400"));
        assert!(get(format!("/callback?token=sl_abc%2D1&state={state}")).starts_with("HTTP/1.1 200"));
        assert_eq!(t.join().unwrap().unwrap(), "sl_abc-1");
    }

    #[test]
    fn access_denied_ends_the_attempt() {
        let p = begin().unwrap();
        let (port, state) = (p.port, p.state.clone());
        let t = std::thread::spawn(move || wait(p));
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET /callback?error=access_denied&state={state} HTTP/1.1\r\n\r\n").unwrap();
        assert_eq!(t.join().unwrap().unwrap_err(), SignInError::Denied);
    }

    #[test]
    fn cancel_stops_waiting() {
        let p = begin().unwrap();
        p.cancel.store(true, Ordering::Relaxed);
        assert_eq!(wait(p).unwrap_err(), SignInError::Cancelled);
    }
}
