//! Fetches the demo's real logos and headshots once, straight from the Sources' CDNs, into
//! `tests/fixtures/images/real/` (gitignored: they're the leagues' and teams' marks and the
//! Sources' photos, so the repo doesn't redistribute them). Headless screenshots read that cache:
//!
//! ```sh
//! cargo test --test all image_fixtures:: -- --ignored --nocapture
//! SPORTSLINE_IMAGE_CACHE=tests/fixtures/images/real cargo run -- --snap out.png --scene detail
//! ```

use sportsline::media::disk::{DEFAULT_CAP, Disk};
use sportsline::media::fetch::Http;
use sportsline::media::{Loader, Mode, Options, Shown};

#[test]
#[ignore = "fetches from the network"]
fn fetch_the_demos_real_images() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/images/real");
    let loader = Loader::new(Options {
        mode: Mode::Inline,
        base: String::new(), // the CDNs themselves, not a server's copy
        disk: Some(Disk::new(&dir, DEFAULT_CAP)),
        fetch: Some(Box::new(Http::new())),
        notify: Box::new(|| {}),
        memory_cap: 64 * 1024 * 1024,
    });
    let mut ok = 0;
    for url in sportsline::demo::image_urls() {
        let shown = loader.get(&url, 96);
        let fine = matches!(shown, Shown::Ready(_));
        ok += fine as usize;
        println!("{} {url}", if fine { "ok  " } else { "FAIL" });
    }
    println!("{ok} images in {}", dir.display());
    assert!(ok > 0);
}
