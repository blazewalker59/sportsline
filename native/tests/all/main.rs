//! Every integration test in one binary: one link instead of thirteen, and libtest runs
//! them all in parallel rather than one binary after another. Each file is a module.

mod entities;
mod fantasy_extras;
mod image_fixtures;
mod images;
mod keyboard;
mod keymap;
mod live_actions;
mod live_timeline;
mod matchup;
mod narrowing;
#[cfg(feature = "phone")]
mod phone;
mod standings;
mod timeline_keys;
mod ui;
mod updates;
