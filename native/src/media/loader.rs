//! The image loader. Views ask for `(url, pixels)` every frame; the answer is a map lookup under
//! a short lock: drawn pixels when they're decoded, else nothing (the view draws its fallback).
//! A miss queues the URL once; `WORKERS` background threads get its bytes (the disk cache,
//! revalidating with ETag / Last-Modified once stale, else the network: the server's `/logo`
//! copy, then the CDN), decode them once per pixel size with Rune (`ImageCache::load_scaled`, so
//! SVG rasterizes straight to that size and rasters downsample), and wake the UI. Failures are
//! remembered with a retry time, so nothing is refetched every frame.
//!
//! Decoded images live in an LRU capped by their decoded bytes; the disk cache has its own cap.
//! `Mode::Inline` (headless tooling and tests) does the same work on the asking thread, offline.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rune::Pixels;
use rune::image::{Image, ImageCache};

use super::disk::{self, Disk, Meta};
use super::fetch::{Fetch, FetchError, Reply, Validators, image_type};
use super::source;

/// Downloads at once.
pub const WORKERS: usize = 4;
/// Decoded pixels kept in memory (an 80 px logo at 2× is ~100 KB with mips).
pub const MEMORY_CAP: usize = 96 * 1024 * 1024;
/// Images kept in memory, whatever their size.
pub const MEMORY_ENTRIES: usize = 2048;
/// Retry after a failure that may pass (offline, 5xx).
pub const RETRY_SOON: Duration = Duration::from_secs(60);
/// Retry after one that won't soon (404, not an image, can't decode).
pub const RETRY_LATE: Duration = Duration::from_secs(6 * 60 * 60);

/// One decoded size of one image.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub url: String,
    /// The longest side, in device pixels.
    pub px: u32,
}

/// How a key stands.
#[derive(Clone, Debug)]
pub enum Status {
    Pending,
    Ready(Image),
    Failed { retry_at: Instant, why: String },
}

/// What a view gets.
#[derive(Clone, Debug)]
pub enum Shown {
    /// Still coming: draw the fallback.
    Loading,
    /// Draw these.
    Ready(Pixels),
    /// Won't come (for now): draw the fallback.
    Failed,
}

impl Shown {
    pub fn pixels(self) -> Option<Pixels> {
        match self {
            Shown::Ready(p) => Some(p),
            _ => None,
        }
    }
}

struct Slot {
    status: Status,
    used: u64,
    bytes: usize,
}

#[derive(Default)]
struct Inner {
    slots: HashMap<Key, Slot>,
    /// URLs waiting for a worker.
    queue: VecDeque<String>,
    /// Sizes asked for per URL, queued or being worked on. A URL here isn't queued again.
    wanted: HashMap<String, Vec<u32>>,
    clock: u64,
    decoded: usize,
    workers: usize,
    shutdown: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Worker threads; the UI is woken when an image is ready.
    Threaded,
    /// On the asking thread, before returning (headless tooling and tests: their time is virtual).
    Inline,
}

/// Where bytes come from and what the loader does with them.
pub struct Options {
    pub mode: Mode,
    /// The server, for its `/logo` copy ("" for none).
    pub base: String,
    pub disk: Option<Disk>,
    /// None: offline, the disk cache only (stale entries still show).
    pub fetch: Option<Box<dyn Fetch>>,
    /// Called (from a worker) when images became ready or failed; the app wakes its UI.
    pub notify: Box<dyn Fn() + Send + Sync>,
    pub memory_cap: usize,
}

struct Shared {
    inner: Mutex<Inner>,
    work: Condvar,
    opts: Options,
    images: ImageCache,
    /// Network requests made (for tests and the log).
    requests: AtomicUsize,
}

#[derive(Clone)]
pub struct Loader {
    shared: Arc<Shared>,
}

/// Why getting the bytes failed, and when to try again.
#[derive(Debug)]
struct Failure {
    why: String,
    late: bool,
}

impl Loader {
    pub fn new(opts: Options) -> Loader {
        // Images are decoded on Rune's shared decoder threads; this loader waits for them on its
        // own workers and wakes the UI itself, so the cache's waker has nothing to do.
        let images = ImageCache::new(Arc::new(|| {}));
        Loader {
            shared: Arc::new(Shared {
                inner: Mutex::new(Inner::default()),
                work: Condvar::new(),
                opts,
                images,
                requests: AtomicUsize::new(0),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.shared.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `url` at `px` device pixels (its longest side). Never blocks on the network or a decode
    /// in `Mode::Threaded`: a miss queues the work and returns `Loading`.
    pub fn get(&self, url: &str, px: u32) -> Shown {
        let px = px.clamp(1, 4096);
        let key = Key { url: url.to_string(), px };
        let now = Instant::now();
        {
            let mut g = self.lock();
            g.clock += 1;
            let clock = g.clock;
            match g.slots.get_mut(&key) {
                Some(slot) => {
                    slot.used = clock;
                    match &slot.status {
                        Status::Ready(img) => return Shown::Ready(img.pixels().clone()),
                        Status::Pending => return Shown::Loading,
                        Status::Failed { retry_at, .. } if now < *retry_at => return Shown::Failed,
                        Status::Failed { .. } => slot.status = Status::Pending,
                    }
                }
                None => {
                    g.slots.insert(key.clone(), Slot { status: Status::Pending, used: clock, bytes: 0 });
                }
            }
            match g.wanted.get_mut(url) {
                Some(sizes) => sizes.push(px),
                None => {
                    g.wanted.insert(url.to_string(), vec![px]);
                    g.queue.push_back(url.to_string());
                }
            }
            if self.shared.opts.mode == Mode::Threaded {
                self.spawn_workers(&mut g);
                self.shared.work.notify_one();
                return Shown::Loading;
            }
        }
        // Inline: do it now, then answer.
        while let Some(url) = self.next_inline() {
            self.work_on(&url);
        }
        match self.status(&key) {
            Some(Status::Ready(img)) => Shown::Ready(img.pixels().clone()),
            Some(Status::Pending) => Shown::Loading,
            _ => Shown::Failed,
        }
    }

    /// How `key` stands, without asking for it.
    pub fn status(&self, key: &Key) -> Option<Status> {
        self.lock().slots.get(key).map(|s| s.status.clone())
    }

    /// Network requests made so far.
    pub fn requests(&self) -> usize {
        self.shared.requests.load(Ordering::Relaxed)
    }

    /// Decoded bytes held in memory.
    pub fn decoded_bytes(&self) -> usize {
        self.lock().decoded
    }

    /// Wait until nothing is queued or in progress (tests and tooling), at most `timeout`.
    pub fn idle(&self, timeout: Duration) -> bool {
        let end = Instant::now() + timeout;
        loop {
            if self.lock().wanted.is_empty() {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn next_inline(&self) -> Option<String> {
        self.lock().queue.pop_front()
    }

    fn spawn_workers(&self, g: &mut Inner) {
        while g.workers < WORKERS.min(g.queue.len() + g.workers) {
            g.workers += 1;
            let me = self.clone();
            let spawned = std::thread::Builder::new().name("sportsline-images".into()).spawn(move || me.worker());
            if spawned.is_err() {
                g.workers -= 1;
                break;
            }
        }
    }

    fn worker(&self) {
        loop {
            let url = {
                let mut g = self.lock();
                loop {
                    if g.shutdown {
                        return;
                    }
                    if let Some(u) = g.queue.pop_front() {
                        break u;
                    }
                    g = self.shared.work.wait(g).unwrap_or_else(|e| e.into_inner());
                }
            };
            self.work_on(&url);
            (self.shared.opts.notify)();
        }
    }

    /// Get `url`'s bytes, then decode every size asked for (including sizes asked for while
    /// this ran), then let the URL be queued again.
    fn work_on(&self, url: &str) {
        let bytes = self.bytes(url);
        loop {
            let sizes = {
                let mut g = self.lock();
                let sizes = g.wanted.get_mut(url).map(std::mem::take).unwrap_or_default();
                if sizes.is_empty() {
                    g.wanted.remove(url);
                    return;
                }
                sizes
            };
            let mut done = vec![];
            for px in dedup(sizes) {
                let status = match &bytes {
                    Ok(b) => self.decode(url, b, px),
                    Err(f) => failed(f),
                };
                done.push((px, status));
            }
            let mut g = self.lock();
            for (px, status) in done {
                let bytes = match &status {
                    Status::Ready(img) => img.decoded_bytes(),
                    _ => 0,
                };
                let key = Key { url: url.to_string(), px };
                let clock = g.clock;
                let old = g.slots.insert(key, Slot { status, used: clock, bytes }).map_or(0, |s| s.bytes);
                g.decoded = g.decoded.saturating_sub(old) + bytes;
            }
            self.evict(&mut g);
        }
    }

    fn decode(&self, url: &str, bytes: &Arc<[u8]>, px: u32) -> Status {
        let img = self.shared.images.load_scaled(bytes.clone(), px as f32, 1.0);
        match img.wait() {
            Ok(_) => Status::Ready(img),
            Err(e) => {
                crate::log::info("images", format!("can't decode {url}: {e}"));
                Status::Failed { retry_at: Instant::now() + RETRY_LATE, why: e.to_string() }
            }
        }
    }

    /// Drop the least recently used decoded images past the caps (never one being loaded).
    fn evict(&self, g: &mut Inner) {
        let cap = self.shared.opts.memory_cap;
        if g.decoded <= cap && g.slots.len() <= MEMORY_ENTRIES {
            return;
        }
        let mut old: Vec<(u64, Key)> =
            g.slots.iter().filter(|(_, s)| !matches!(s.status, Status::Pending)).map(|(k, s)| (s.used, k.clone())).collect();
        old.sort_by_key(|(used, _)| *used);
        for (_, key) in old {
            if g.decoded <= cap / 10 * 9 && g.slots.len() <= MEMORY_ENTRIES / 10 * 9 {
                break;
            }
            if let Some(s) = g.slots.remove(&key) {
                g.decoded = g.decoded.saturating_sub(s.bytes);
            }
        }
    }

    /// `url`'s bytes: fresh from disk, else revalidated or fetched, else stale from disk.
    fn bytes(&self, url: &str) -> Result<Arc<[u8]>, Failure> {
        let o = &self.shared.opts;
        let cached = o.disk.as_ref().and_then(|d| d.get(url));
        let now = disk::now();
        let Some(fetch) = &o.fetch else {
            return cached.map(|e| e.body).ok_or(Failure { why: "not cached (offline)".into(), late: false });
        };
        if let Some(e) = cached.as_ref().filter(|e| e.meta.is_fresh(now)) {
            return Ok(e.body.clone());
        }
        let sources = source::candidates(url, &o.base);
        if sources.is_empty() {
            return Err(Failure { why: "not an image host the app uses".into(), late: true });
        }
        let validators = cached
            .as_ref()
            .map(|e| Validators { etag: e.meta.etag.clone(), last_modified: e.meta.last_modified.clone() })
            .unwrap_or_default();
        let mut last = Failure { why: "no source".into(), late: false };
        for (i, src) in sources.iter().enumerate() {
            let more = i + 1 < sources.len();
            self.shared.requests.fetch_add(1, Ordering::Relaxed);
            match fetch.get(&src.url, &validators) {
                Ok(Reply::NotModified { cache_control, age, etag }) => {
                    if let Some(e) = &cached {
                        let mut meta = e.meta.clone();
                        meta.fetched_at = now;
                        meta.max_age = disk::freshness(cache_control.as_deref(), age).unwrap_or(0);
                        if etag.is_some() {
                            meta.etag = etag;
                        }
                        if let Some(d) = &o.disk {
                            let _ = d.refresh(&meta);
                        }
                        return Ok(e.body.clone());
                    }
                    // A 304 to an unconditional request: ask the next source.
                    last = Failure { why: "304 without a cached copy".into(), late: false };
                }
                Ok(Reply::Body { bytes, content_type, etag, last_modified, cache_control, age }) => {
                    if !image_type(content_type.as_deref()) {
                        last = Failure { why: format!("not an image ({})", content_type.unwrap_or_default()), late: true };
                        continue;
                    }
                    let body: Arc<[u8]> = bytes.into();
                    if let (Some(d), Some(max_age)) = (&o.disk, disk::freshness(cache_control.as_deref(), age)) {
                        let meta = Meta { url: url.to_string(), etag, last_modified, content_type, fetched_at: now, max_age, size: 0 };
                        if let Err(e) = d.put(meta, &body) {
                            crate::log::warn("images", format!("can't cache {url}: {e}"));
                        }
                    }
                    return Ok(body);
                }
                // The server's copy doesn't take this host (an older server): the CDN may.
                Err(FetchError::Status(400 | 403)) if src.proxy && more => {}
                Err(FetchError::Status(status @ (404 | 410))) => {
                    last = Failure { why: format!("HTTP {status}"), late: true };
                    // The copy answers 502 for an upstream 404, so a 404 is the CDN's: final.
                    break;
                }
                Err(e @ (FetchError::TooLarge | FetchError::NotImage(_))) => last = Failure { why: e.to_string(), late: true },
                Err(e) => last = Failure { why: e.to_string(), late: false },
            }
        }
        // Couldn't refresh it: an old copy beats none (offline, a CDN hiccup).
        if let Some(e) = cached {
            return Ok(e.body);
        }
        crate::log::info("images", format!("{url}: {}", last.why));
        Err(last)
    }
}

impl Loader {
    /// Stop the workers (they exit once their current image is done).
    pub fn shutdown(&self) {
        self.lock().shutdown = true;
        self.shared.work.notify_all();
    }
}

fn failed(f: &Failure) -> Status {
    let wait = if f.late { RETRY_LATE } else { RETRY_SOON };
    Status::Failed { retry_at: Instant::now() + wait, why: f.why.clone() }
}

fn dedup(mut v: Vec<u32>) -> Vec<u32> {
    v.sort_unstable();
    v.dedup();
    v
}
