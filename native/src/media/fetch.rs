//! Fetching an image's bytes over HTTP, conditionally when the cache has validators. The real
//! fetcher is the app's own HTTP stack (`api::agent`: ureq with rustls, the app's User-Agent);
//! tests swap in their own `Fetch`.

use std::io::Read;

/// What the cache knows to revalidate with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Validators {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

/// A successful answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// 304: the cached bytes are still good.
    NotModified { cache_control: Option<String>, age: Option<u64>, etag: Option<String> },
    Body {
        bytes: Vec<u8>,
        content_type: Option<String>,
        etag: Option<String>,
        last_modified: Option<String>,
        cache_control: Option<String>,
        age: Option<u64>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The server answered with this status.
    Status(u16),
    /// No answer (offline, DNS, TLS, timeout).
    Transport(String),
    /// Bigger than `MAX_BYTES`.
    TooLarge,
    /// Not an image (`Content-Type`).
    NotImage(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::Status(s) => write!(f, "HTTP {s}"),
            FetchError::Transport(e) => write!(f, "{e}"),
            FetchError::TooLarge => write!(f, "too large"),
            FetchError::NotImage(t) => write!(f, "not an image ({t})"),
        }
    }
}

/// The largest image the app downloads: logos and headshots are a few KB; this is generous.
pub const MAX_BYTES: u64 = 4 * 1024 * 1024;

pub trait Fetch: Send + Sync {
    fn get(&self, url: &str, validators: &Validators) -> Result<Reply, FetchError>;
}

/// The app's HTTP client.
pub struct Http {
    agent: ureq::Agent,
}

impl Http {
    pub fn new() -> Http {
        Http { agent: crate::api::agent(std::time::Duration::from_secs(15)) }
    }
}

impl Default for Http {
    fn default() -> Self {
        Http::new()
    }
}

/// A `Content-Type` that can be an image (some CDNs say `application/octet-stream`; Rune sniffs
/// the bytes, so only types that are clearly something else are refused).
pub fn image_type(content_type: Option<&str>) -> bool {
    let t = content_type.unwrap_or("").split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    t.is_empty() || t.starts_with("image/") || t == "application/octet-stream" || t == "binary/octet-stream"
}

impl Fetch for Http {
    fn get(&self, url: &str, v: &Validators) -> Result<Reply, FetchError> {
        let mut req = self.agent.get(url).set("Accept", "image/png,image/svg+xml,image/webp,image/jpeg,image/*;q=0.8");
        if let Some(e) = &v.etag {
            req = req.set("If-None-Match", e);
        }
        if let Some(m) = &v.last_modified {
            req = req.set("If-Modified-Since", m);
        }
        let res = match req.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(status, _)) => return Err(FetchError::Status(status)),
            Err(e) => return Err(FetchError::Transport(e.to_string())),
        };
        let header = |name: &str| res.header(name).map(str::to_string);
        let age = res.header("age").and_then(|a| a.trim().parse().ok());
        if res.status() == 304 {
            return Ok(Reply::NotModified { cache_control: header("cache-control"), age, etag: header("etag") });
        }
        if !(200..300).contains(&res.status()) {
            return Err(FetchError::Status(res.status()));
        }
        let content_type = header("content-type");
        if !image_type(content_type.as_deref()) {
            return Err(FetchError::NotImage(content_type.unwrap_or_default()));
        }
        if res.header("content-length").and_then(|l| l.trim().parse::<u64>().ok()).is_some_and(|l| l > MAX_BYTES) {
            return Err(FetchError::TooLarge);
        }
        let (etag, last_modified, cache_control) = (header("etag"), header("last-modified"), header("cache-control"));
        let mut bytes = vec![];
        res.into_reader().take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|e| FetchError::Transport(e.to_string()))?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(FetchError::TooLarge);
        }
        Ok(Reply::Body { bytes, content_type, etag, last_modified, cache_control, age })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn image_types() {
        use super::image_type;
        assert!(image_type(Some("image/png")));
        assert!(image_type(Some("image/svg+xml; charset=utf-8")));
        assert!(image_type(Some("application/octet-stream")));
        assert!(image_type(None));
        assert!(!image_type(Some("text/html; charset=utf-8")));
        assert!(!image_type(Some("application/json")));
    }
}
