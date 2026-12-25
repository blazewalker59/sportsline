//! Sportsline for Mac: the live Timeline, Predictions and Fantasy, on Rune, reading the same
//! `/api/v1` and `/live` the web app's data comes from (docs/adr/0013, docs/api-v1.md).
//!
//! - `api`: the v1 types and the HTTP client.
//! - `timeline`: the Timeline's items and Games, merged by id (Revisions, Overturns, Removals),
//!   with the Stakes the server tags them with (Fantasy Starters, Prediction Legs).
//! - `backend`, `live`: requests on a worker thread and the `/live` socket, as `Response`s.
//! - `auth`: signing in through the browser and the Keychain.
//! - `app`: state, actions and the reducer; `ui`: the views.
//! - `keys`: the one keymap (key handling, the menu bar, ⌘K, the ⌘/ help, keycap hints).
//! - `demo`: sample data for demo mode and tests.
//! - `phone`: the iPhone app's front end (docs/design/iphone.md), only with that feature.
//! - `media`: team logos, headshots and League marks (async loader, disk cache, `/logo`).
//! - `update`: in-app updates (Check for Updates…, the signed manifest, install and rollback).

// Setting a Lineup waits for its owner's approval too (docs/design/iphone.md, "ROSTER").
#[cfg(all(feature = "lineup", target_os = "ios", not(target_abi = "sim")))]
compile_error!("the `lineup` feature isn't approved for a build that can be installed");
// Cash out waits for its owner's approval: until then it can't be built for an iPhone at all, only for
// the simulator and this Mac (docs/design/iphone-cash-out.md).
#[cfg(all(feature = "cash-out", target_os = "ios", not(target_abi = "sim")))]
compile_error!("the `cash-out` feature isn't approved for a build that can be installed");

pub mod api;
pub mod app;
pub mod auth;
pub mod backend;
pub mod cashout;
pub mod config;
pub mod demo;
pub mod keys;
pub mod live;
pub mod log;
pub mod media;
pub mod net;
pub mod notify;
#[cfg(feature = "phone")]
pub mod phone;
pub mod prefs;
pub mod timeline;
pub mod ui;
pub mod update;
