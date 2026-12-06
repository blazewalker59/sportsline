//! `sportsline`: the Mac app. `--sign-out` forgets the saved sign-in for `SPORTSLINE_URL`;
//! `--probe-live` prints raw `/live` frames (needs `SPORTSLINE_TOKEN`). Debug builds also take
//! Rune's headless tooling flags (`--snap`, `--tree`, `--script`, `--scene`).

use std::process::ExitCode;

use sportsline::api::{Client, TimelineQuery};
use sportsline::config::Config;
use sportsline::{app, auth, live};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The updater's helper (update/helper.rs): no window, no config, just the install.
    if args.first().map(String::as_str) == Some(sportsline::update::helper::FLAG) {
        let Some(plan) = args.get(1) else { return ExitCode::from(2) };
        return ExitCode::from(sportsline::update::run_helper(std::path::Path::new(plan)) as u8);
    }
    let config = Config::from_env();
    if args.iter().any(|a| a == "--sign-out") {
        auth::forget(&config.base);
        println!("Signed out of {} (Keychain item \"{}\" removed).", config.host(), auth::service(&config.base));
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--probe-live") {
        let Some(token) = config.token.as_deref() else {
            eprintln!("--probe-live needs SPORTSLINE_TOKEN");
            return ExitCode::FAILURE;
        };
        let client = Client::new(&config.base, token);
        // All's Follows as the server resolves them.
        let result = client
            .timeline(&TimelineQuery::Scope("all".into()), None)
            .map_err(|e| e.to_string())
            .and_then(|page| live::probe(&client, &page.follows));
        if let Err(e) = result {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    app::run();
    ExitCode::SUCCESS
}
