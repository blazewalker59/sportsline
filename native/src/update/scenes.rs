//! The update sheet's states for headless tooling and tests (`--scene update-available` …):
//! an installed beta build 124 being offered build 131. Marked in the header, as every
//! injected scene is.

use std::path::PathBuf;

use super::{Availability, Info, Manifest, Sheet, helper, manifest, sig};
use crate::app::State;

/// This copy, as an installed beta build.
pub fn installed(s: &mut State) {
    let info = Info {
        id: "dev.sportsline.mac".into(),
        executable: "sportsline".into(),
        version: "0.1.0".into(),
        build: 124,
        channel: Some("beta".into()),
    };
    let keys = vec![sig::SecretKey::from_seed(&[7; 32]).map(|k| k.public()).expect("key")];
    s.update.avail = Availability::Ready { bundle: "/Applications/Sportsline.app".into(), info, channel: "beta".into(), keys };
    s.update.last_checked = Some(chrono::Local::now().timestamp() - 40 * 60);
}

/// The build on offer.
pub fn offered() -> Manifest {
    Manifest {
        schema: manifest::SCHEMA,
        channel: "beta".into(),
        version: "0.1.1".into(),
        build: 131,
        url: format!("https://github.com/{}/releases/download/mac-beta-131/Sportsline-0.1.1-131.zip", super::REPO),
        size: 24_318_402,
        sha256: "0".repeat(64),
        signature: String::new(),
        notes: [
            "- Check for Updates… in the app menu, and Settings › Updates",
            "- Timeline: Catch-up keeps your place after a reconnect",
            "- Fantasy: Who Has? answers from the Matchup pane",
            "- Fix the board's row layout at narrow widths",
        ]
        .join("\n"),
        minimum_system_version: "13.0".into(),
        published_at: "2026-12-05T18:00:00Z".into(),
    }
}

fn with(s: &mut State, sheet: Sheet) {
    installed(s);
    s.update.sheet = Some(sheet);
    s.note = Some("UPDATE SHEET");
}

pub fn available(s: &mut State) {
    with(s, Sheet::Available(offered()));
}

pub fn downloading(s: &mut State) {
    let m = offered();
    let got = m.size * 3 / 5;
    with(s, Sheet::Downloading { m, got });
}

pub fn installing(s: &mut State) {
    with(s, Sheet::Installing(offered()));
}

pub fn up_to_date(s: &mut State) {
    with(s, Sheet::UpToDate);
}

pub fn failed(s: &mut State) {
    let m = offered();
    with(
        s,
        Sheet::Failed {
            message: format!("Couldn’t install {}: the download doesn’t match what was signed (SHA-256).", super::describe(&m)),
            retry: Some(m),
        },
    );
}

pub fn offline(s: &mut State) {
    with(
        s,
        Sheet::Failed {
            message: "Couldn’t check for updates: you’re offline, or GitHub can’t be reached. Try again when you’re connected.".into(),
            retry: None,
        },
    );
}

pub fn cant_install(s: &mut State) {
    let path = PathBuf::from("/Users/you/Downloads/Sportsline.app");
    with(
        s,
        Sheet::CantInstall {
            m: offered(),
            why: "macOS is running Sportsline from a temporary, read-only copy (it was opened from Downloads or a disk image)".into(),
            path,
            applications: Some("/Applications/Sportsline.app".into()),
        },
    );
}

pub fn dev_build(s: &mut State) {
    s.update.sheet = Some(Sheet::Unavailable(
        "This is a development build (cargo run). Updates replace an installed Sportsline.app; build one with native/scripts/bundle.sh."
            .into(),
    ));
    s.note = Some("UPDATE SHEET");
}

pub fn updated(s: &mut State) {
    let m = offered();
    with(
        s,
        Sheet::Done(helper::Outcome {
            ok: true,
            message: format!("Updated to {}.", super::describe(&m)),
            from_build: 124,
            to_build: m.build,
            to_version: m.version.clone(),
            notes: m.notes.clone(),
        }),
    );
}

pub fn rolled_back(s: &mut State) {
    with(
        s,
        Sheet::Done(helper::Outcome {
            ok: false,
            message: "Sportsline 0.1.1 (build 131) didn’t start (it quit as soon as it started), so 0.1.0 (build 124) was put back.".into(),
            from_build: 124,
            to_build: 131,
            to_version: "0.1.1".into(),
            notes: String::new(),
        }),
    );
}

/// Settings › Updates with an update found.
pub fn settings(s: &mut State) {
    installed(s);
    s.update.found = Some(offered());
    s.open_settings_tab(crate::app::extras::SettingsTab::Updates);
    s.note = Some("UPDATE STATE");
}
