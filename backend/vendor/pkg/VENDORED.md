# Vendored: Blood packages

- Source: https://github.com/anomalyco/blood, tag `v0.0.19` (commit 2d107f1), MIT (LICENSE, © Anomaly).
- `tls/`, `tls/io/`: unchanged (vendored so `http` and the backend share one `tls`).
- `http/`, patched (each change marked `SPORTSLINE:`, with tests):
  - a reply's `Connection` header may name any field (RFC 9110 §7.6.1). ESPN sends
    `Connection: Transfer-Encoding` on every reply, which the client refused
    (`client/client.blood`, `client/sportsline_patch_tests.blood`);
  - `http.Reader.feed(bytes)` is public, so a TLS 1.2 transport (`slnet`) can reuse its framing
    (`fetch.blood`).
- `sql/`, patched: `FromVal` for `f64`/`f32` also reads `Val.Int` (D1 answers JSON numbers, so a
  REAL `3.0` arrives as `3`). `sql/sqlite/` is vendored only to depend on it.
