//! Signing in with Google through the browser (docs/adr/0013, "Native sign-in"), and out.

use rune::Tx;

use super::{Auth, State};
use crate::api::Client;
use crate::{auth, backend, log};

/// "Sign in with Google": bind the loopback listener, open the browser on /native/connect, and
/// wait off the UI thread. `tx` opens the browser; without one (tooling) nothing opens.
pub fn start(s: &mut State, tx: Option<&mut Tx>) {
    start_with(s, |url| match tx {
        Some(tx) => tx.open_url(url).map_err(|e| format!("{e:?}")),
        None => Ok(()),
    });
}

/// `start`, with the sign-in page opened by `open` (the iPhone's is a sheet over the app).
pub fn start_with(s: &mut State, open: impl FnOnce(&str) -> Result<(), String>) {
    // No listener in a released iPhone app: it signs in with a one-use code (phone/sign_in.rs).
    if cfg!(all(target_os = "ios", not(feature = "loopback"))) {
        return;
    }
    let pending = match auth::begin() {
        Ok(p) => p,
        Err(e) => {
            s.signed_out(Some(format!("Couldn't start signing in: {e}")));
            return;
        }
    };
    let connect_base = s.config.dev.connect_url.clone().unwrap_or_else(|| s.config.base.clone());
    let url = auth::connect_url(&connect_base, pending.port, &pending.state, &auth::device_name());
    s.signin_cancel = Some(pending.cancel.clone());
    s.signin_url = Some(url.clone());
    s.auth = Auth::Waiting;
    if let Some(opener) = s.config.dev.opener.clone() {
        // Dev builds only (config.rs): a program to play the browser, given the URL.
        if let Err(e) = std::process::Command::new(&opener).arg(&url).spawn() {
            s.signed_out(Some(format!("Couldn't run {opener}: {e}")));
            return;
        }
    } else if let Err(e) = open(&url) {
        s.signed_out(Some(format!("Couldn't open the browser: {e}")));
        return;
    }
    if rune::is_headless() {
        return;
    }
    let base = s.config.base.clone();
    let spawned = std::thread::Builder::new().name("sportsline-sign-in".into()).spawn(move || {
        let token = match auth::wait(pending) {
            Ok(t) => t,
            Err(e) => {
                let why = e.user_message();
                backend::on_ui(move |s, _| {
                    if s.auth == Auth::Waiting {
                        s.signed_out(why);
                    }
                });
                return;
            }
        };
        backend::activate();
        keep(&base, &token);
    });
    if let Err(e) = spawned {
        s.signed_out(Some(format!("Couldn't start signing in: {e}")));
    }
}

/// A new token: check it, keep it in the Keychain and open the app. Blocks, off the UI thread.
pub(crate) fn keep(base: &str, token: &str) {
    let client = Client::new(base, token);
    match backend::boot(&client) {
        Ok(b) => {
            if let Err(e) = auth::save(base, token) {
                log::warn("auth", format!("couldn't keep the sign-in: {e}"));
            }
            log::info("auth", "signed in");
            backend::on_ui(move |s, _| s.signed_in(client, false, Some(b)));
        }
        Err(e) => {
            log::warn("auth", format!("new token refused: {e}"));
            let why = e.user_message();
            backend::on_ui(move |s, _| s.signed_out(Some(why)));
        }
    }
}

/// Sign out: the session ends and the saved token is forgotten.
pub fn sign_out(s: &mut State) {
    if s.auth == (Auth::SignedIn { from_env: false }) {
        let base = s.config.base.clone();
        std::thread::spawn(move || auth::forget(&base));
    }
    s.signed_out(None);
}
