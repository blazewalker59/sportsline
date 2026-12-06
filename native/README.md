# Sportsline native (experimental)

A throwaway macOS prototype of the Sportsline Timeline built with
[Rune](https://github.com/anomalyco/rune), a GPU-rendered Rust UI framework.
It uses hard-coded mock data; it does not talk to the Sportsline API yet.
Optional and separate from the web app: nothing in the web build or CI uses it.

## Run it (macOS)

Requires Rust via [rustup](https://rustup.rs). The pinned toolchain
(`rust-toolchain.toml`) installs itself on first build.

```sh
cd native
cargo run --release
```

The first build downloads and compiles Rune (a few minutes); later builds are fast.

Headless screenshot (debug build):

```sh
cargo run -- --snap out.png --scene detail --theme dark
```

Screenshots from the spike are in `screenshots/`.

Rune is pinned to `dev` rev `804d4a0910a3ed623ff244e72fc20490cdb98ce3`. When bumping it,
update every line in `[patch.crates-io]` in `Cargo.toml` to the same rev.
