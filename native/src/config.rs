//! Where the app talks to and how it's run, read once from the environment.
//!
//! `SPORTSLINE_URL` and `SPORTSLINE_TOKEN` work in every build. The `dev` switches (an opener
//! command, another connect page, self-tests) only in debug builds or with the `dev` feature: a
//! release build never runs a command or signs in anywhere but its server because of the
//! environment it was started in.

/// The production server, and release builds' default.
pub const PRODUCTION_URL: &str = "https://sportsline.dev";
/// The local dev server (`bun run dev`), and debug builds' default.
pub const LOCAL_URL: &str = "http://localhost:3000";

#[derive(Clone, Debug, Default)]
pub struct Dev {
    /// Run this program with the connect URL instead of opening the browser.
    pub opener: Option<String>,
    /// Serve `/native/connect` from here instead of the server.
    pub connect_url: Option<String>,
    /// Start signing in as soon as the sign-in screen shows.
    pub autosignin: bool,
    /// After loading, page back once and open a Game, without clicks.
    pub selftest: bool,
}

#[derive(Clone, Debug)]
pub struct Config {
    /// Server origin, no trailing slash.
    pub base: String,
    /// `SPORTSLINE_TOKEN`: use this token, never stored (a developer's override).
    pub token: Option<String>,
    pub dev: Dev,
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

const DEV_ENABLED: bool = cfg!(any(debug_assertions, feature = "dev"));

impl Config {
    pub fn from_env() -> Config {
        let default = if cfg!(debug_assertions) { LOCAL_URL } else { PRODUCTION_URL };
        let dev = if DEV_ENABLED {
            Dev {
                opener: var("SPORTSLINE_OPENER"),
                connect_url: var("SPORTSLINE_CONNECT_URL"),
                autosignin: var("SPORTSLINE_AUTOSIGNIN").is_some(),
                selftest: var("SPORTSLINE_SELFTEST").is_some(),
            }
        } else {
            Dev::default()
        };
        Config { base: normalize(&var("SPORTSLINE_URL").unwrap_or_else(|| default.into())), token: var("SPORTSLINE_TOKEN"), dev }
    }

    /// The server's host, as the top bar shows it.
    pub fn host(&self) -> &str {
        host(&self.base)
    }
}

pub fn normalize(base: &str) -> String {
    base.trim().trim_end_matches('/').to_string()
}

pub fn host(base: &str) -> &str {
    base.trim_start_matches("https://").trim_start_matches("http://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_names_the_host() {
        assert_eq!(normalize(" https://sportsline.dev/ "), "https://sportsline.dev");
        assert_eq!(host("http://localhost:3000"), "localhost:3000");
    }
}
