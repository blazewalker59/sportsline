//! The on-disk image cache (`~/Library/Caches/Sportsline/images`): each image's bytes as
//! `<key>.img` beside `<key>.json` (its URL, validators and freshness), keyed by the SHA-256 of
//! the image's own URL (never the proxied address, so the server's copy and the CDN share one
//! entry). Writes go to a temporary file and are renamed into place, so a crash never leaves a
//! torn entry; reads touch the image's mtime, and the least recently used entries go first when
//! the cache passes its size cap. Only the loader's worker threads touch it.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// What the cache keeps about an image besides its bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub url: String,
    #[serde(default)]
    pub etag: Option<String>,
    #[serde(default)]
    pub last_modified: Option<String>,
    #[serde(default)]
    pub content_type: Option<String>,
    /// When the bytes were last confirmed (fetched, or a 304), in Unix seconds.
    pub fetched_at: u64,
    /// How long after `fetched_at` they're fresh without asking again, in seconds.
    pub max_age: u64,
    pub size: u64,
}

impl Meta {
    pub fn is_fresh(&self, now: u64) -> bool {
        now < self.fetched_at.saturating_add(self.max_age)
    }
}

/// One cached image.
#[derive(Clone, Debug)]
pub struct Entry {
    pub meta: Meta,
    pub body: Arc<[u8]>,
}

pub struct Disk {
    dir: PathBuf,
    cap: u64,
    /// Bytes on disk, counted on first use (None until then).
    total: Mutex<Option<u64>>,
}

/// The default cap: logos and headshots are a few KB each, so this holds thousands.
pub const DEFAULT_CAP: u64 = 100 * 1024 * 1024;

/// Seconds since the epoch.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The cache's place for this user: `~/Library/Caches/Sportsline/images`.
pub fn default_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Caches/Sportsline/images"))
}

/// The cache key for `url`: hex SHA-256, so file names are safe and fixed-length.
pub fn key(url: &str) -> String {
    let d = ring::digest::digest(&ring::digest::SHA256, url.as_bytes());
    d.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

impl Disk {
    pub fn new(dir: impl Into<PathBuf>, cap: u64) -> Disk {
        Disk { dir: dir.into(), cap, total: Mutex::new(None) }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn paths(&self, url: &str) -> (PathBuf, PathBuf) {
        let k = key(url);
        (self.dir.join(format!("{k}.img")), self.dir.join(format!("{k}.json")))
    }

    /// The entry for `url`, if it's whole (its meta names this URL and the size matches).
    pub fn get(&self, url: &str) -> Option<Entry> {
        let (img, json) = self.paths(url);
        let meta: Meta = serde_json::from_slice(&fs::read(&json).ok()?).ok()?;
        if meta.url != url {
            return None;
        }
        let body = fs::read(&img).ok()?;
        if body.len() as u64 != meta.size {
            return None;
        }
        // Recently used: the size cap evicts by this.
        if let Ok(f) = fs::File::options().append(true).open(&img) {
            let _ = f.set_modified(SystemTime::now());
        }
        Some(Entry { meta, body: body.into() })
    }

    /// Store `body` for `meta.url` (its `size` is set here).
    pub fn put(&self, mut meta: Meta, body: &[u8]) -> std::io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        meta.size = body.len() as u64;
        let (img, json) = self.paths(&meta.url);
        // Counted before this write, so the new file isn't counted twice.
        let before = self.total();
        let old = fs::metadata(&img).map_or(0, |m| m.len());
        write_atomic(&img, body)?;
        write_atomic(&json, &serde_json::to_vec(&meta).map_err(std::io::Error::other)?)?;
        let total = before.saturating_sub(old).saturating_add(meta.size);
        *self.total.lock().unwrap_or_else(|e| e.into_inner()) = Some(total);
        if total > self.cap {
            self.evict();
        }
        Ok(())
    }

    /// Record a revalidation (a 304): new freshness and validators, same bytes.
    pub fn refresh(&self, meta: &Meta) -> std::io::Result<()> {
        let (_, json) = self.paths(&meta.url);
        write_atomic(&json, &serde_json::to_vec(meta).map_err(std::io::Error::other)?)
    }

    /// Bytes of images on disk.
    fn measure(&self) -> u64 {
        self.images().iter().map(|(_, len, _)| len).sum()
    }

    /// Every image file: path, size, last use.
    fn images(&self) -> Vec<(PathBuf, u64, SystemTime)> {
        let Ok(dir) = fs::read_dir(&self.dir) else { return vec![] };
        dir.filter_map(|e| {
            let e = e.ok()?;
            let p = e.path();
            if p.extension()? != "img" {
                return None;
            }
            let m = e.metadata().ok()?;
            Some((p, m.len(), m.modified().unwrap_or(UNIX_EPOCH)))
        })
        .collect()
    }

    /// Remove the least recently used entries until the cache is under 80% of its cap.
    pub fn evict(&self) {
        let mut files = self.images();
        files.sort_by_key(|(_, _, used)| *used);
        let mut total: u64 = files.iter().map(|(_, len, _)| len).sum();
        let goal = self.cap / 10 * 8;
        for (path, len, _) in files {
            if total <= goal {
                break;
            }
            let _ = fs::remove_file(&path);
            let _ = fs::remove_file(path.with_extension("json"));
            total = total.saturating_sub(len);
        }
        *self.total.lock().unwrap_or_else(|e| e.into_inner()) = Some(total);
    }

    /// Bytes on disk now (for tests and the log).
    pub fn total(&self) -> u64 {
        *self.total.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| self.measure())
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
    }
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// How long a response may be used without asking again, from its `Cache-Control` (and `Age`):
/// None for `no-store` (keep it out of the disk cache), 0 for `no-cache`, else `max-age` (or a
/// day when the server gives none), at most 30 days.
pub fn freshness(cache_control: Option<&str>, age: Option<u64>) -> Option<u64> {
    const DEFAULT: u64 = 24 * 60 * 60;
    const MAX: u64 = 30 * 24 * 60 * 60;
    let mut max_age = None;
    for d in cache_control.unwrap_or("").split(',').map(|d| d.trim().to_ascii_lowercase()) {
        if d == "no-store" {
            return None;
        }
        if d == "no-cache" {
            max_age = Some(0);
            break;
        }
        if let Some(v) = d.strip_prefix("max-age=") {
            max_age = v.trim_matches('"').parse::<u64>().ok();
        }
    }
    Some(max_age.unwrap_or(DEFAULT).saturating_sub(age.unwrap_or(0)).min(MAX))
}

/// A short pause for tests that compare mtimes.
#[cfg(test)]
pub fn tick() {
    std::thread::sleep(std::time::Duration::from_millis(20));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(url: &str) -> Meta {
        Meta { url: url.into(), etag: Some("\"v1\"".into()), fetched_at: now(), max_age: 60, ..Meta::default() }
    }

    #[test]
    fn round_trips_and_rejects_torn_entries() {
        let dir = tempfile::tempdir().unwrap();
        let disk = Disk::new(dir.path(), DEFAULT_CAP);
        assert!(disk.get("https://a.espncdn.com/x.png").is_none());
        disk.put(meta("https://a.espncdn.com/x.png"), b"PNGDATA").unwrap();
        let e = disk.get("https://a.espncdn.com/x.png").expect("hit");
        assert_eq!(&*e.body, b"PNGDATA");
        assert_eq!(e.meta.size, 7);
        assert_eq!(e.meta.etag.as_deref(), Some("\"v1\""));
        // A truncated body is a miss, not garbage.
        let k = key("https://a.espncdn.com/x.png");
        fs::write(dir.path().join(format!("{k}.img")), b"PNG").unwrap();
        assert!(disk.get("https://a.espncdn.com/x.png").is_none());
        assert!(fs::read_dir(dir.path()).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().contains(".tmp")));
    }

    #[test]
    fn evicts_the_least_recently_used_past_the_cap() {
        let dir = tempfile::tempdir().unwrap();
        let disk = Disk::new(dir.path(), 1000);
        let body = vec![7u8; 300];
        for i in 0..3 {
            disk.put(meta(&format!("https://a.espncdn.com/{i}.png")), &body).unwrap();
            tick();
        }
        // 0 is used again, so 1 is now the oldest.
        assert!(disk.get("https://a.espncdn.com/0.png").is_some());
        tick();
        disk.put(meta("https://a.espncdn.com/3.png"), &body).unwrap();
        assert!(disk.total() <= 800, "under 80% of the cap: {}", disk.total());
        assert!(disk.get("https://a.espncdn.com/1.png").is_none(), "least recently used went first");
        assert!(disk.get("https://a.espncdn.com/0.png").is_some());
        assert!(disk.get("https://a.espncdn.com/3.png").is_some());
    }

    #[test]
    fn freshness_reads_cache_control() {
        assert_eq!(freshness(Some("public, max-age=604800"), None), Some(604800));
        assert_eq!(freshness(Some("max-age=600"), Some(100)), Some(500));
        assert_eq!(freshness(Some("no-cache"), None), Some(0));
        assert_eq!(freshness(Some("private, no-store"), None), None);
        assert_eq!(freshness(None, None), Some(86400));
        assert_eq!(freshness(Some("max-age=999999999"), None), Some(30 * 86400));
        let m = Meta { fetched_at: 100, max_age: 10, ..Meta::default() };
        assert!(m.is_fresh(109) && !m.is_fresh(110));
    }
}
