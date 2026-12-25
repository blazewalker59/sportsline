//! Logging to stderr. Warnings always; the rest with `SPORTSLINE_LOG=1`. Never log a token:
//! messages carry ids, counts, URLs without credentials, and error text, and `redact` strips
//! anything that looks like an `sl_` token from error text that came from elsewhere.

use std::sync::OnceLock;

pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("SPORTSLINE_LOG").is_some())
}

/// Replace every `sl_…` token in `text` with `sl_…` (in case an error echoes a URL or header).
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("sl_") {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 3..];
        let len = tail.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).unwrap_or(tail.len());
        out.push_str(if len >= 8 { "sl_…" } else { &rest[i..i + 3 + len] });
        rest = &tail[len..];
    }
    out.push_str(rest);
    out
}

pub fn info(area: &str, msg: impl AsRef<str>) {
    if enabled() {
        eprintln!("sportsline {area}: {}", redact(msg.as_ref()));
    }
}

pub fn warn(area: &str, msg: impl AsRef<str>) {
    let line = format!("sportsline {area}: {}", redact(msg.as_ref()));
    #[cfg(target_os = "ios")]
    system(&line);
    #[cfg(not(target_os = "ios"))]
    eprintln!("{line}");
}

/// An installed iPhone app's stderr goes nowhere. The system's log can be read in Console, from a Mac with
/// the phone plugged in.
#[cfg(target_os = "ios")]
#[allow(unsafe_code)]
fn system(line: &str) {
    use objc2_foundation::NSString;
    unsafe extern "C" {
        fn NSLog(format: *const NSString, ...);
    }
    let (format, line) = (NSString::from_str("%{public}@"), NSString::from_str(line));
    // One `%@`, one object, both alive for the call.
    unsafe { NSLog(&*format, &*line) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_tokens_but_not_short_words() {
        assert_eq!(redact("bad sl_abcdefgh1234 here"), "bad sl_… here");
        assert_eq!(redact("Bearer sl_localNativeTestToken0123456789abcdefghijk"), "Bearer sl_…");
        assert_eq!(redact("sl_ab and parcel_x"), "sl_ab and parcel_x");
    }
}
