//! The update sheet (Check for Updates…, or an automatic check that found one) and
//! Settings › Updates. Return presses the sheet's main button (Install and Relaunch), Space the
//! focused one, Esc is Later.

use rune::{El, ScrollSpec, col, row, text};

use super::Ui;
use super::actions::modal_w;
use super::record::segmented;
use super::theme::*;
use crate::app::State;
use crate::update::{Availability, Sheet, channel_name, describe, manifest};

/// Notes as the sheet lists them (at most this many lines).
const NOTE_LINES: usize = 14;

/// The sheet's width: room for Skip This Version, Later and Install and Relaunch in a row.
const SHEET_W: f32 = 560.0;

/// The sheet's main button: focused when it opens, and Return presses it wherever focus is
/// (AppKit's default button); Space presses the focused one.
fn primary(key: &'static str, label: &str, k: Sig) -> El {
    button(key, label, true, k).focus_ring(2.0, 2.0, signal()).autofocus().default_button()
}

fn secondary(key: &'static str, label: &str, k: Sig) -> El {
    button(key, label, false, k).focus_ring(2.0, 2.0, signal())
}

/// The sheet's buttons, trailing (the main one last, as macOS puts it); a leading one
/// (Skip This Version, Show in Finder) sits apart at the start.
fn buttons(items: Vec<El>) -> El {
    buttons_split(None, items)
}

fn buttons_split(leading: Option<El>, items: Vec<El>) -> El {
    let mut r = row().key("update-buttons").w_full().gap(10.0).mt(4.0).center_y();
    if let Some(l) = leading {
        r = r.child(l);
    }
    r = r.child(row().grow(1.0).min_w(0.0));
    for b in items {
        r = r.child(b);
    }
    r
}

fn notes_box(notes: &str, k: Sig) -> Option<El> {
    let lines: Vec<&str> = notes.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return None;
    }
    let mut c = col().key("update-notes").w_full().gap(4.0).padding(12.0).radius(12.0).fill(k.well);
    for l in lines.iter().take(NOTE_LINES) {
        c = c.child(wrapping(l.to_string()).font(SMALL).color(k.fg));
    }
    if lines.len() > NOTE_LINES {
        c = c.child(text(format!("+ {} MORE", lines.len() - NOTE_LINES)).font(LABEL_LIGHT).color(k.muted));
    }
    Some(
        col()
            .w_full()
            .gap(6.0)
            .child(text("WHAT’S NEW").font(LABEL).color(k.muted))
            .child(col().key("update-notes-scroll").w_full().max_h(220.0).child(c).scroll(ScrollSpec::default())),
    )
}

fn headline(t: impl Into<String>, k: Sig) -> El {
    wrapping(t).key("update-headline").font(HEADLINE).color(k.fg)
}

fn body(t: impl Into<String>, k: Sig) -> El {
    wrapping(t).key("update-message").font(SMALL).color(k.fg)
}

fn meta(t: impl Into<String>, k: Sig) -> El {
    wrapping(t).key("update-meta").font(LABEL_LIGHT).color(k.muted)
}

/// The update sheet, when one is up.
pub fn sheet(s: &State, ui: Ui) -> Option<El> {
    let k = ui.k;
    let u = &s.update;
    let (version, build, channel) = u.current();
    let have = match build {
        Some(b) => format!("{version} (build {b})"),
        None => version.clone(),
    };
    let mut c = col().w_full().gap(12.0);
    let title = match u.sheet.as_ref()? {
        Sheet::Checking => {
            c = c
                .child(headline("Checking for updates…", k))
                .child(meter_indeterminate(k))
                .child(buttons(vec![secondary("update-later", "Cancel", k).autofocus().on_press(|s: &mut State| s.update_later())]));
            "Software Update"
        }
        Sheet::UpToDate => {
            let on = channel.as_deref().map(channel_name).map(|c| format!(" on the {c} channel")).unwrap_or_default();
            c = c
                .child(headline("You’re up to date", k))
                .child(body(format!("Sportsline {have} is the newest version{on}."), k))
                .child(buttons(vec![primary("update-ok", "OK", k).on_press(|s: &mut State| s.update_later())]));
            "Software Update"
        }
        Sheet::Available(m) => {
            let mut line = format!("BUILD {} · {}", m.build, m.size_label().to_uppercase());
            if let Some(ch) = &channel {
                line.push_str(&format!(" · {}", ch.to_uppercase()));
            }
            line.push_str(&format!(" · YOU HAVE {}", have.to_uppercase()));
            c = c.child(headline(format!("Sportsline {} is available", m.version), k)).child(meta(line, k));
            if let Some(n) = notes_box(&m.notes, k) {
                c = c.child(n);
            }
            c = c
                .child(body("Sportsline quits, the new version replaces this one, and it opens again where you were signed in.", k))
                .child(buttons(vec![
                    secondary("update-skip", "Skip This Version", k).on_press(|s: &mut State| s.skip_update()),
                    secondary("update-later", "Later", k).on_press(|s: &mut State| s.update_later()),
                    primary("update-install", "Install and Relaunch", k).on_press(|s: &mut State| s.install_update()),
                ]));
            "Software Update"
        }
        Sheet::Downloading { m, got } => {
            let frac = if m.size == 0 { 0.0 } else { *got as f64 / m.size as f64 };
            c = c
                .child(headline(format!("Downloading Sportsline {}", m.version), k))
                .child(meter(frac, k).key("update-progress").role("progressbar").label(format!("{:.0}%", frac * 100.0)))
                .child(meta(format!("{} OF {}", manifest::size_label(*got), m.size_label()).to_uppercase(), k))
                .child(buttons(vec![secondary("update-cancel", "Cancel", k).autofocus().on_press(|s: &mut State| s.update_later())]));
            "Software Update"
        }
        Sheet::Installing(m) => {
            c = c
                .child(headline(format!("Installing Sportsline {}", m.version), k))
                .child(meter(1.0, k).key("update-progress"))
                .child(body("Checking the signature, unpacking it beside this copy and checking its code signature.", k));
            "Software Update"
        }
        Sheet::Relaunching(m) => {
            c = c.child(headline("Relaunching…", k)).child(body(format!("{} opens in a moment.", describe(m)), k));
            "Software Update"
        }
        Sheet::Failed { message, retry } => {
            c = c.child(headline("Couldn’t update", k)).child(body(message.clone(), k));
            let mut b = vec![];
            if retry.is_some() {
                b.push(secondary("update-later", "Later", k).on_press(|s: &mut State| s.update_later()));
                b.push(primary("update-retry", "Try Again", k).on_press(|s: &mut State| s.install_update()));
            } else {
                b.push(secondary("update-later", "Close", k).on_press(|s: &mut State| s.update_later()));
                b.push(primary("update-retry", "Try Again", k).on_press(|s: &mut State| s.check_for_updates(true)));
            }
            c = c.child(buttons(b));
            "Software Update"
        }
        Sheet::CantInstall { m, why, path, applications } => {
            c = c
                .child(headline(format!("Sportsline {} can’t be installed here", m.version), k))
                .child(body(format!("{why}."), k))
                .child(meta(path.display().to_string(), k));
            let p = path.clone();
            let finder = secondary("update-reveal", "Show in Finder", k).on_press(move |_: &mut State| reveal(&p));
            let mut b = vec![];
            match applications {
                Some(a) => {
                    c = c.child(body(format!("Install it in Applications ({}) instead? Open it from there from now on.", a.display()), k));
                    b.push(secondary("update-later", "Later", k).on_press(|s: &mut State| s.update_later()));
                    b.push(
                        primary("update-move", "Install in Applications", k).on_press(|s: &mut State| s.install_update_in_applications()),
                    );
                }
                None => {
                    c = c.child(body("Move Sportsline to your Applications folder, open it from there, and check again.", k));
                    b.push(primary("update-later", "OK", k).on_press(|s: &mut State| s.update_later()));
                }
            }
            c = c.child(buttons_split(Some(finder), b));
            "Software Update"
        }
        Sheet::TooOld { m, have } => {
            c = c
                .child(headline(format!("Sportsline {} needs macOS {}", m.version, m.minimum_system_version), k))
                .child(body(format!("This Mac has macOS {have}. Sportsline {} keeps working as it is.", version), k))
                .child(buttons(vec![primary("update-ok", "OK", k).on_press(|s: &mut State| s.update_later())]));
            "Software Update"
        }
        Sheet::Unavailable(why) => {
            c = c
                .child(headline("Updates aren’t available", k))
                .child(body(why.clone(), k))
                .child(buttons(vec![primary("update-ok", "OK", k).on_press(|s: &mut State| s.update_later())]));
            "Software Update"
        }
        Sheet::Done(o) => {
            c = c.child(headline(
                if o.ok { format!("Updated to Sportsline {}", o.to_version) } else { "The update didn’t install".into() },
                k,
            ));
            c = c.child(body(o.message.clone(), k));
            if o.ok
                && let Some(n) = notes_box(&o.notes, k)
            {
                c = c.child(n);
            }
            c = c.child(buttons(vec![primary("update-ok", "OK", k).on_press(|s: &mut State| s.update_later())]));
            "Software Update"
        }
    };
    Some(modal_w("update-sheet", title, c, ui, |s: &mut State| s.update_later(), SHEET_W))
}

/// While checking: a meter with nothing lit (Signal has no spinner).
fn meter_indeterminate(k: Sig) -> El {
    meter(0.0, k).key("update-progress").role("progressbar").label("Checking")
}

fn reveal(p: &std::path::Path) {
    let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(p).status();
}

/// When updates were last checked, as Settings says it.
pub fn checked_label(at: Option<i64>) -> String {
    let Some(at) = at else { return "Never".into() };
    let Some(t) = chrono::DateTime::from_timestamp(at, 0) else { return "Never".into() };
    let t = t.with_timezone(&chrono::Local);
    let today = chrono::Local::now().date_naive();
    if t.date_naive() == today {
        format!("Today at {}", t.format("%-I:%M %p"))
    } else if Some(t.date_naive()) == today.pred_opt() {
        format!("Yesterday at {}", t.format("%-I:%M %p"))
    } else {
        t.format("%b %-d at %-I:%M %p").to_string()
    }
}

/// Settings › Updates.
pub fn panel(s: &State, k: Sig) -> El {
    let u = &s.update;
    let (version, build, channel) = u.current();
    let mut about = card(k)
        .key("update-about")
        .child(text("THIS COPY").font(LABEL).color(k.muted))
        .child(text(format!("Sportsline {version}")).key("update-version").font(BODY_BOLD).color(k.fg));
    let mut facts = vec![];
    if let Some(b) = build {
        facts.push(format!("BUILD {b}"));
    }
    if let Some(c) = &channel {
        facts.push(format!("{} CHANNEL", c.to_uppercase()));
    }
    if !facts.is_empty() {
        about = about.child(text(facts.join(" · ")).key("update-channel").font(LABEL_LIGHT).color(k.muted));
    }
    if let Availability::Unavailable(why) = &u.avail
        && !why.is_empty()
    {
        about = about.child(wrapping(why.clone()).key("update-unavailable").font(SMALL).color(k.muted));
    }

    let mut check =
        card(k)
            .key("update-check")
            .child(row().w_full().center_y().child(text("SOFTWARE UPDATE").font(LABEL).color(k.muted).w(0.0).grow(1.0)).child(
                pill("update-check-now", "CHECK NOW", k).label("Check for Updates").on_press(|s: &mut State| s.check_for_updates(true)),
            ))
            .child(
                text(format!("LAST CHECKED · {}", checked_label(u.last_checked).to_uppercase()))
                    .key("update-last-checked")
                    .font(LABEL_LIGHT)
                    .color(k.muted),
            );
    if let Some(e) = &u.last_error {
        check = check.child(wrapping(format!("The last check failed: {e}.")).key("update-error").font(SMALL).color(k.live));
    }
    if let Some(m) = &u.found {
        let m2 = m.clone();
        check = check.child(
            row()
                .key("update-found")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(wrapping(format!("{} is available.", describe(m))).font(SMALL).color(k.fg).w(0.0).grow(1.0))
                .child(pill("update-found-open", "INSTALL…", k).on_press(move |s: &mut State| {
                    s.update.sheet = Some(Sheet::Available(m2.clone()));
                })),
        );
    }

    let auto = card(k)
        .key("update-auto")
        .child(text("CHECK AUTOMATICALLY").font(LABEL).color(k.muted))
        .child(segmented(
            "update-auto-toggle",
            "Check for updates automatically",
            &[(false, "OFF"), (true, "ON")],
            u.auto,
            |s, v| s.set_update_auto(v),
            k,
        ))
        .child(
            wrapping("At launch and every 6 hours. An update is never installed without you choosing Install and Relaunch.")
                .font(SMALL)
                .color(k.muted),
        );
    col().key("updates").w_full().gap(12.0).child(about).child(check).child(auto)
}
