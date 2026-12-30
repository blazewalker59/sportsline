//! Team logos, player headshots and League marks: the images the web shows, from the URLs the
//! API already hands out (`TeamRef.logoUrl`, `headshotUrl`, a Follow's `logoUrl`/`headshotUrl`).
//!
//! Views call `team_logo`, `logo`, `headshot` or `league_logo` with the size they draw at, every
//! frame; each is a map lookup that returns decoded pixels once they're ready and `None` until
//! then (or when there's no image, or it failed), so the view draws its fallback (the initials
//! or the team's colour) in the same box: no layout shift. The work happens on the loader's
//! threads (`loader`), with a disk cache (`disk`) and the server's `/logo` copy (`source`).
//!
//! - HiDPI: sizes are points; `begin_frame` takes the window's scale, and each image is decoded
//!   once per device-pixel size (SVG rasterized at it, rasters downsampled to it).
//! - Theme: like the web's TeamLogo, light mode shows a Source's light-background mark when it
//!   has one, and the usual dark-background mark if that fails.

pub mod disk;
pub mod fetch;
pub mod loader;
pub mod source;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::Pixels;

use crate::api::{League, TeamRef};
pub use loader::{Loader, Mode, Options, Shown};

static LOADER: RwLock<Option<Loader>> = RwLock::new(None);

thread_local! {
    /// The frame being built: the window's scale and whether it's dark.
    static FRAME: Cell<(f32, bool)> = const { Cell::new((2.0, true)) };
}

/// Use `loader` for every image from now on (None: no images; every view draws its fallback).
pub fn install(loader: Option<Loader>) {
    let old = std::mem::replace(&mut *LOADER.write().unwrap_or_else(|e| e.into_inner()), loader);
    if let Some(old) = old {
        old.shutdown();
    }
}

#[cfg(test)]
thread_local! {
    /// A test's own loader, so unit tests elsewhere in the crate never see it.
    static TEST_LOADER: std::cell::RefCell<Option<Loader>> = const { std::cell::RefCell::new(None) };
}

/// The installed loader.
pub fn loader() -> Option<Loader> {
    #[cfg(test)]
    if let Some(l) = TEST_LOADER.with(|t| t.borrow().clone()) {
        return Some(l);
    }
    LOADER.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Take the images off this device: an account was deleted, and they say who it followed. Blocks.
#[cfg(feature = "phone")]
pub fn forget_all() {
    if rune::is_headless() || cfg!(test) {
        return;
    }
    if let Some(dir) = disk::default_dir()
        && let Err(e) = std::fs::remove_dir_all(dir)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        crate::log::warn("media", format!("couldn't clear the images: {e}"));
    }
}

/// The app's loader: worker threads, `~/Library/Caches/Sportsline/images`, the server's `/logo`
/// copy at `base`. Headless tooling reads only the cache in `SPORTSLINE_IMAGE_CACHE` (offline, on
/// the view's thread, so screenshots are deterministic) and shows no images without it.
pub fn start(base: &str) {
    let memory_cap = loader::MEMORY_CAP;
    if rune::is_headless() {
        let loader = std::env::var_os("SPORTSLINE_IMAGE_CACHE").map(|dir| {
            Loader::new(Options {
                mode: Mode::Inline,
                base: String::new(),
                disk: Some(disk::Disk::new(dir, u64::MAX)),
                fetch: None,
                notify: Box::new(|| {}),
                memory_cap,
            })
        });
        install(loader);
        return;
    }
    let disk = disk::default_dir().map(|d| disk::Disk::new(d, disk::DEFAULT_CAP));
    install(Some(Loader::new(Options {
        mode: Mode::Threaded,
        base: base.to_string(),
        disk,
        fetch: Some(Box::new(fetch::Http::new())),
        notify: Box::new(wake_ui),
        memory_cap,
    })));
}

/// Re-run the view once for any number of images that landed together.
fn wake_ui() {
    static PENDING: AtomicBool = AtomicBool::new(false);
    if !PENDING.swap(true, Ordering::AcqRel) {
        crate::backend::on_ui(|_, _| PENDING.store(false, Ordering::Release));
    }
}

/// Called at the top of the view: the window's scale (device pixels per point) and theme.
pub fn begin_frame(scale: f32, dark: bool) {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    FRAME.with(|f| f.set((scale, dark)));
}

fn frame() -> (f32, bool) {
    FRAME.with(Cell::get)
}

/// Device pixels for `size` points.
pub fn px(size: f32) -> u32 {
    (size.max(1.0) * frame().0).ceil() as u32
}

/// The image at `url` drawn `size` points square (its longest side), if it's ready.
pub fn image(url: &str, size: f32) -> Option<Pixels> {
    shown(url, px(size)).pixels()
}

fn shown(url: &str, px: u32) -> Shown {
    match loader() {
        Some(l) if !url.is_empty() => l.get(url, px),
        _ => Shown::Failed,
    }
}

/// A Team's logo at `size` points, for the theme (see the module docs).
pub fn team_logo(team: &TeamRef, size: f32) -> Option<Pixels> {
    logo(team.logo_url.as_deref(), size)
}

/// A logo URL (a Source's dark-background mark) at `size` points, for the theme.
pub fn logo(url: Option<&str>, size: f32) -> Option<Pixels> {
    logo_on(url, size, frame().1)
}

/// Whether the frame being built is dark.
pub fn dark() -> bool {
    frame().1
}

/// A logo for a background that's dark (or light) whatever the theme: a Score card, say (the
/// web's `surface`).
pub fn logo_on(url: Option<&str>, size: f32, dark_surface: bool) -> Option<Pixels> {
    let url = url?;
    let px = px(size);
    if !dark_surface && let Some(light) = source::light_logo(url) {
        match shown(&light, px) {
            Shown::Ready(p) => return Some(p),
            Shown::Loading => return None,
            Shown::Failed => {}
        }
    }
    shown(url, px).pixels()
}

/// A headshot at `size` points across, to fill a circle: decoded a little larger, since the
/// Sources' headshots are wider than tall (ESPN's 128×93) and the circle crops the sides.
pub fn headshot(url: Option<&str>, size: f32) -> Option<Pixels> {
    shown(url?, px(size * 1.4)).pixels()
}

/// A League's mark at `size` points (the web's LeagueLogo).
pub fn league_logo(league: League, size: f32) -> Option<Pixels> {
    image(source::league_logo(league), size)
}
