//! The loader against a scripted network: cache hit, miss and revalidation, fallbacks, the
//! worker threads never blocking the asker, and each format the Sources use decoding.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use super::disk::{self, Disk, Meta};
use super::fetch::{Fetch, FetchError, Reply, Validators};
use super::loader::{Key, Loader, Mode, Options, Shown, Status};

const LOGO: &str = "https://a.espncdn.com/combiner/i?img=/i/teamlogos/nfl/500-dark/kc.png&w=80&h=80";
const BASE: &str = "https://sportsline.test";

type Handler = Box<dyn Fn(&str, &Validators) -> Result<Reply, FetchError> + Send + Sync>;

/// A scripted network: answers by URL, logs every request.
struct Net {
    handler: Handler,
    log: Mutex<Vec<(String, Validators)>>,
}

impl Net {
    fn new(handler: impl Fn(&str, &Validators) -> Result<Reply, FetchError> + Send + Sync + 'static) -> Arc<Net> {
        Arc::new(Net { handler: Box::new(handler), log: Mutex::new(vec![]) })
    }
    fn urls(&self) -> Vec<String> {
        self.log.lock().unwrap().iter().map(|(u, _)| u.clone()).collect()
    }
}

struct Wire(Arc<Net>);
impl Fetch for Wire {
    fn get(&self, url: &str, v: &Validators) -> Result<Reply, FetchError> {
        self.0.log.lock().unwrap().push((url.to_string(), v.clone()));
        (self.0.handler)(url, v)
    }
}

fn body(bytes: Vec<u8>, etag: &str) -> Reply {
    Reply::Body {
        bytes,
        content_type: Some("image/png".into()),
        etag: Some(etag.into()),
        last_modified: None,
        cache_control: Some("public, max-age=604800".into()),
        age: None,
    }
}

fn loader(mode: Mode, disk: Option<Disk>, net: Option<&Arc<Net>>) -> Loader {
    Loader::new(Options {
        mode,
        base: BASE.into(),
        disk,
        fetch: net.map(|n| Box::new(Wire(n.clone())) as Box<dyn Fetch>),
        notify: Box::new(|| {}),
        memory_cap: super::loader::MEMORY_CAP,
    })
}

// ------------------------------------------------------------ generated images (no licensing)

fn raster(w: u32, h: u32, format: image::ImageFormat) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([(x * 255 / w) as u8, (y * 255 / h) as u8, 160, 255]));
    let mut out = Cursor::new(vec![]);
    match format {
        image::ImageFormat::Jpeg => image::DynamicImage::ImageRgba8(img).to_rgb8().write_to(&mut out, format).unwrap(),
        _ => img.write_to(&mut out, format).unwrap(),
    }
    out.into_inner()
}

pub fn png(w: u32, h: u32) -> Vec<u8> {
    raster(w, h, image::ImageFormat::Png)
}

fn svg() -> Vec<u8> {
    br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100"><circle cx="50" cy="50" r="45" fill="#c8102e"/><path d="M30 30h40v40H30z" fill="#fff"/></svg>"##.to_vec()
}

fn ready_size(l: &Loader, url: &str, px: u32) -> Option<[u32; 2]> {
    match l.status(&Key { url: url.into(), px }) {
        Some(Status::Ready(img)) => img.size(),
        _ => None,
    }
}

// ------------------------------------------------------------ cache

#[test]
fn a_miss_goes_through_the_servers_copy_and_lands_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let net = Net::new(|_, _| Ok(body(png(80, 80), "\"a\"")));
    let l = loader(Mode::Inline, Some(Disk::new(dir.path(), disk::DEFAULT_CAP)), Some(&net));
    assert!(matches!(l.get(LOGO, 48), Shown::Ready(_)));
    assert_eq!(net.urls(), vec![super::source::proxied(LOGO, BASE)], "one request, to /logo");
    assert_eq!(ready_size(&l, LOGO, 48), Some([48, 48]), "downsampled to the size asked for");
    let entry = Disk::new(dir.path(), disk::DEFAULT_CAP).get(LOGO).expect("cached under the logo's own URL");
    assert_eq!(entry.meta.etag.as_deref(), Some("\"a\""));
    assert_eq!(entry.meta.max_age, 604800);

    // Asked again, every frame: no more requests.
    for _ in 0..100 {
        assert!(matches!(l.get(LOGO, 48), Shown::Ready(_)));
    }
    // Another size decodes again from the same bytes, from disk.
    assert!(matches!(l.get(LOGO, 96), Shown::Ready(_)));
    assert_eq!(net.urls().len(), 1);

    // A new launch (empty memory) reads the disk: still no request.
    let again = loader(Mode::Inline, Some(Disk::new(dir.path(), disk::DEFAULT_CAP)), Some(&net));
    assert!(matches!(again.get(LOGO, 48), Shown::Ready(_)));
    assert_eq!(net.urls().len(), 1, "a fresh disk entry is a hit");
}

fn stale(dir: &std::path::Path, bytes: &[u8]) {
    let meta = Meta { url: LOGO.into(), etag: Some("\"old\"".into()), fetched_at: disk::now() - 10, max_age: 5, ..Meta::default() };
    Disk::new(dir, disk::DEFAULT_CAP).put(meta, bytes).unwrap();
}

#[test]
fn a_stale_entry_revalidates_with_its_etag_and_keeps_its_bytes_on_304() {
    let dir = tempfile::tempdir().unwrap();
    stale(dir.path(), &png(64, 64));
    let net = Net::new(|_, v| {
        assert_eq!(v.etag.as_deref(), Some("\"old\""));
        Ok(Reply::NotModified { cache_control: Some("max-age=3600".into()), age: None, etag: None })
    });
    let l = loader(Mode::Inline, Some(Disk::new(dir.path(), disk::DEFAULT_CAP)), Some(&net));
    assert!(matches!(l.get(LOGO, 32), Shown::Ready(_)));
    assert_eq!(net.urls().len(), 1);
    let meta = Disk::new(dir.path(), disk::DEFAULT_CAP).get(LOGO).unwrap().meta;
    assert!(meta.is_fresh(disk::now()), "the 304 renewed it");
    assert_eq!(meta.max_age, 3600);
    assert_eq!(meta.etag.as_deref(), Some("\"old\""));
}

#[test]
fn a_stale_entry_is_replaced_when_the_image_changed() {
    let dir = tempfile::tempdir().unwrap();
    stale(dir.path(), &png(64, 64));
    let net = Net::new(|_, _| Ok(body(png(20, 10), "\"new\"")));
    let l = loader(Mode::Inline, Some(Disk::new(dir.path(), disk::DEFAULT_CAP)), Some(&net));
    assert!(matches!(l.get(LOGO, 40), Shown::Ready(_)));
    assert_eq!(ready_size(&l, LOGO, 40), Some([20, 10]), "the new image, never upscaled");
    assert_eq!(Disk::new(dir.path(), disk::DEFAULT_CAP).get(LOGO).unwrap().meta.etag.as_deref(), Some("\"new\""));
}

#[test]
fn offline_or_failing_a_stale_copy_still_shows() {
    let dir = tempfile::tempdir().unwrap();
    stale(dir.path(), &png(64, 64));
    let net = Net::new(|_, _| Err(FetchError::Transport("offline".into())));
    let l = loader(Mode::Inline, Some(Disk::new(dir.path(), disk::DEFAULT_CAP)), Some(&net));
    assert!(matches!(l.get(LOGO, 32), Shown::Ready(_)));
    assert_eq!(net.urls().len(), 2, "tried the copy, then the CDN");
    let off = loader(Mode::Inline, Some(Disk::new(dir.path(), disk::DEFAULT_CAP)), None);
    assert!(matches!(off.get(LOGO, 32), Shown::Ready(_)), "no network at all: the disk");
    assert!(matches!(off.get("https://a.espncdn.com/missing.png", 32), Shown::Failed));
}

#[test]
fn a_server_that_refuses_the_host_falls_back_to_the_cdn() {
    let net = Net::new(|url, _| if url.starts_with(BASE) { Err(FetchError::Status(403)) } else { Ok(body(png(8, 8), "\"x\"")) });
    let l = loader(Mode::Inline, None, Some(&net));
    let mlb = "https://img.mlbstatic.com/mlb-photos/image/upload/w_120/v1/people/592450/headshot/silo/current";
    assert!(matches!(l.get(mlb, 40), Shown::Ready(_)));
    assert_eq!(net.urls(), vec![super::source::proxied(mlb, BASE), mlb.to_string()]);
}

// ------------------------------------------------------------ fallbacks

#[test]
fn a_404_fails_once_and_is_not_asked_again_every_frame() {
    let net = Net::new(|url, _| if url.starts_with(BASE) { Err(FetchError::Status(502)) } else { Err(FetchError::Status(404)) });
    let l = loader(Mode::Inline, None, Some(&net));
    assert!(matches!(l.get(LOGO, 32), Shown::Failed));
    for _ in 0..50 {
        assert!(matches!(l.get(LOGO, 32), Shown::Failed));
    }
    assert_eq!(net.urls().len(), 2, "the copy (502 for the CDN's 404), then the CDN, once");
}

#[test]
fn bytes_that_wont_decode_fail_and_html_is_refused() {
    let net = Net::new(|url, _| {
        if url.contains("html") {
            Ok(Reply::Body {
                bytes: b"<html>".to_vec(),
                content_type: Some("text/html".into()),
                etag: None,
                last_modified: None,
                cache_control: None,
                age: None,
            })
        } else {
            Ok(body(b"definitely not a png".to_vec(), "\"bad\""))
        }
    });
    let l = loader(Mode::Inline, None, Some(&net));
    assert!(matches!(l.get(LOGO, 32), Shown::Failed));
    assert!(matches!(l.get("https://a.espncdn.com/html.png", 32), Shown::Failed));
    assert!(matches!(l.get("https://evil.example/x.png", 32), Shown::Failed), "not an image host");
    assert!(!net.urls().iter().any(|u| u.contains("evil")));
}

// ------------------------------------------------------------ threads

#[test]
fn asking_never_blocks_on_the_network_or_a_decode() {
    let (release, gate) = mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let net = Net::new(move |_, _| {
        gate.lock().unwrap().recv_timeout(Duration::from_secs(10)).ok();
        Ok(body(png(80, 80), "\"a\""))
    });
    let woke = Arc::new(AtomicUsize::new(0));
    let w = woke.clone();
    let l = Loader::new(Options {
        mode: Mode::Threaded,
        base: BASE.into(),
        disk: None,
        fetch: Some(Box::new(Wire(net.clone()))),
        notify: Box::new(move || {
            w.fetch_add(1, Ordering::SeqCst);
        }),
        memory_cap: super::loader::MEMORY_CAP,
    });
    let t = Instant::now();
    for _ in 0..1000 {
        assert!(matches!(l.get(LOGO, 48), Shown::Loading));
    }
    assert!(t.elapsed() < Duration::from_millis(500), "1000 asks while the request hangs took {:?}", t.elapsed());
    assert_eq!(woke.load(Ordering::SeqCst), 0);
    release.send(()).unwrap();
    assert!(l.idle(Duration::from_secs(10)));
    assert!(matches!(l.get(LOGO, 48), Shown::Ready(_)));
    assert_eq!(woke.load(Ordering::SeqCst), 1, "the UI was woken once");
    assert_eq!(net.urls().len(), 1, "one request for 1000 asks");
    l.shutdown();
}

#[test]
fn downloads_are_limited_and_shared_between_sizes() {
    let now = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let (n, p) = (now.clone(), peak.clone());
    let net = Net::new(move |_, _| {
        let c = n.fetch_add(1, Ordering::SeqCst) + 1;
        p.fetch_max(c, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(30));
        n.fetch_sub(1, Ordering::SeqCst);
        Ok(body(png(16, 16), "\"a\""))
    });
    let l = Loader::new(Options {
        mode: Mode::Threaded,
        base: String::new(),
        disk: None,
        fetch: Some(Box::new(Wire(net.clone()))),
        notify: Box::new(|| {}),
        memory_cap: super::loader::MEMORY_CAP,
    });
    let urls: Vec<String> = (0..20).map(|i| format!("https://a.espncdn.com/{i}.png")).collect();
    for u in &urls {
        l.get(u, 16);
        l.get(u, 32); // the same image at another size: no second download
    }
    assert!(l.idle(Duration::from_secs(10)));
    assert!(peak.load(Ordering::SeqCst) <= super::loader::WORKERS, "at most {} at once", super::loader::WORKERS);
    let mut counts: HashMap<String, usize> = HashMap::new();
    for u in net.urls() {
        *counts.entry(u).or_default() += 1;
    }
    assert_eq!(counts.len(), 20);
    assert!(counts.values().all(|&c| c == 1), "one download per image: {counts:?}");
    for u in &urls {
        assert!(matches!(l.get(u, 16), Shown::Ready(_)) && matches!(l.get(u, 32), Shown::Ready(_)));
    }
    l.shutdown();
}

#[test]
fn decoded_images_are_kept_under_the_memory_cap() {
    let net = Net::new(|_, _| Ok(body(png(64, 64), "\"a\"")));
    let l = Loader::new(Options {
        mode: Mode::Inline,
        base: String::new(),
        disk: None,
        fetch: Some(Box::new(Wire(net.clone()))),
        notify: Box::new(|| {}),
        memory_cap: 200 * 1024,
    });
    for i in 0..40 {
        l.get(&format!("https://a.espncdn.com/{i}.png"), 64);
    }
    assert!(l.decoded_bytes() <= 200 * 1024, "{} bytes decoded", l.decoded_bytes());
    // The most recent stays; the oldest went (and comes back on demand).
    assert!(matches!(l.status(&Key { url: "https://a.espncdn.com/39.png".into(), px: 64 }), Some(Status::Ready(_))));
    assert!(l.status(&Key { url: "https://a.espncdn.com/0.png".into(), px: 64 }).is_none());
}

// ------------------------------------------------------------ formats

#[test]
fn every_format_the_sources_use_decodes() {
    // ESPN: PNG (logos, headshots); MLB: SVG logos, PNG headshots; NHL: SVG logos, PNG mugs;
    // Sleeper avatars and some CDNs' negotiated answers: JPEG, WebP.
    let cases: Vec<(&str, Vec<u8>, [u32; 2])> = vec![
        ("https://a.espncdn.com/logo.png", png(80, 80), [40, 40]),
        ("https://a.espncdn.com/headshot.png", png(128, 93), [40, 29]),
        ("https://sleepercdn.com/avatar.jpg", raster(60, 60, image::ImageFormat::Jpeg), [40, 40]),
        ("https://a.espncdn.com/x.webp", raster(80, 40, image::ImageFormat::WebP), [40, 20]),
        // SVG rasterizes straight at the size asked for.
        ("https://assets.nhle.com/logos/nhl/svg/TOR_dark.svg", svg(), [40, 40]),
    ];
    let table: HashMap<String, Vec<u8>> = cases.iter().map(|(u, b, _)| (u.to_string(), b.clone())).collect();
    let net = Net::new(move |url, _| Ok(body(table.get(url).cloned().unwrap_or_default(), "\"x\"")));
    let l = Loader::new(Options {
        mode: Mode::Inline,
        base: String::new(),
        disk: None,
        fetch: Some(Box::new(Wire(net))),
        notify: Box::new(|| {}),
        memory_cap: super::loader::MEMORY_CAP,
    });
    for (url, _, size) in &cases {
        assert!(matches!(l.get(url, 40), Shown::Ready(_)), "{url}");
        assert_eq!(ready_size(&l, url, 40), Some(*size), "{url}");
    }
    // An SVG at 3× is crisp, not a blown-up 1× raster.
    assert!(matches!(l.get(cases[4].0, 120), Shown::Ready(_)));
    assert_eq!(ready_size(&l, cases[4].0, 120), Some([120, 120]));
}

#[test]
fn views_get_the_light_mark_in_light_mode_and_hidpi_sizes() {
    let light = "https://a.espncdn.com/combiner/i?img=/i/teamlogos/nfl/500/kc.png&w=80&h=80";
    let net = Net::new(move |url, _| if url == light { Err(FetchError::Status(404)) } else { Ok(body(png(80, 80), "\"a\"")) });
    let l = Loader::new(Options {
        mode: Mode::Inline,
        base: String::new(),
        disk: None,
        fetch: Some(Box::new(Wire(net.clone()))),
        notify: Box::new(|| {}),
        memory_cap: super::loader::MEMORY_CAP,
    });
    super::TEST_LOADER.with(|t| *t.borrow_mut() = Some(l.clone()));
    super::begin_frame(2.0, true);
    assert!(super::logo(Some(LOGO), 20.0).is_some());
    assert!(matches!(l.status(&Key { url: LOGO.into(), px: 40 }), Some(Status::Ready(_))), "20 pt at 2× is 40 px");
    super::begin_frame(1.0, false);
    assert!(super::logo(Some(LOGO), 20.0).is_some(), "light mode: the light mark 404s, so the dark one shows");
    assert_eq!(net.urls().iter().filter(|u| *u == light).count(), 1);
    super::TEST_LOADER.with(|t| *t.borrow_mut() = None);
}
