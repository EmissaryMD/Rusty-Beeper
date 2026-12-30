# Beeper-RS Testing Variant — Changelog

**Release:** `v4.3.308-testing.2`

**Status:** Pre-release testing variant — not for daily production use

**Base:** unofficial `beeper-rs` 4.3.308 (upstream commit `7e86677`)

**Fork:** https://github.com/EmissaryMD/beeper-rs

> **Testing variant notice:** This is an independent, unofficial pre-release build. It is not Beeper Desktop, is not affiliated with or endorsed by Beeper Inc. or Automattic Inc., and has no auto-update or code signing. Keep the official Beeper Desktop app installed as a fallback, and test with `--demo` or copied data before using a real account.

## What this release is

This testing variant is built from the `EmissaryMD/beeper-rs` fork. It combines the security-hardening work, upstream Beeper Desktop tracking tools, and build fixes from the fork's `main` branch into downloadable Linux, native Fedora 45, and Windows binaries.

## Differences from the original Beeper Desktop app

- **Implementation:** Native Rust desktop app (`beeper-rs`, iced + wgpu) instead of the official Electron/TypeScript Beeper Desktop app.
- **Installation and updates:** Standalone Linux, native Fedora 45, and Windows archives built from source in this fork. No installer, auto-updater, package repository, app store listing, or code-signed binaries.
- **Data storage:** Uses its own isolated data folders (`beeper-rs` and `beeper-rs-demo`). It does not write to the original Beeper Desktop `BeeperTexts` folder. Importing copied data from Beeper Desktop is optional.
- **Sign-in:** Email sign-in only. "Continue with Google" is not available.
- **Version tracking:** This build is based on upstream `beeper-rs` 4.3.308 and tracks the Desktop API contract. The latest official Beeper Desktop release is newer (4.3.462 at the time of this release); this variant has not yet been reconciled against the 4.3.462 Desktop API specification.
- **Feature parity:** Implements the public Beeper Desktop API and a large part of the UI, but is experimental and unofficial. Feature coverage and edge-case behavior can differ from the official app.
- **Remote access:** The Desktop API binds to loopback. Remote Access metadata requires `--allow-remote-api` and is intended for a TLS-terminating reverse proxy or tunnel. The server does not terminate TLS itself.
- **Branding:** Independent community project. Beeper and other product names remain trademarks of their respective owners.

## Changes in this testing variant compared with upstream `beeper-rs` 4.3.308

### Security hardening (upstream PR #1196)

- Data and media directories are created and checked at mode `0700`; SQLite database, WAL/SHM sidecars, uploaded media, demo marker, and CLI JSON files use mode `0600`.
- SQLite uses `PRAGMA secure_delete=ON`; the store truncates the WAL on close; orphan media files are removed after loading the assets table.
- Demo access tokens are random per demo store (`bp_tok_demo_…`) instead of a fixed shared secret. A `demo` marker file keeps demo profiles isolated after token rotation, and `--demo` uses `beeper-rs-demo` by default.
- `BEEPER_ACCESS_TOKEN` in the environment prints a visibility warning.
- Desktop API CORS reflects only loopback `http:`/`https:` origins. Unknown `Host` headers return `403`, and duplicate security-sensitive headers are rejected.
- Responses include `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, and `Cache-Control: no-store` unless a route sets its own cache policy.
- Remote Access metadata requires `--allow-remote-api`; the listener stays loopback-bound for a TLS reverse proxy or tunnel.
- CLI help text for `--allow-remote-api` stays within the 100-column help width.

### Beeper Desktop upstream tracking (upstream PR #1197)

- `scripts/desktop_upstream.py check` compares the checkout version with Beeper's official stable update feed.
- `scripts/sync-desktop-spec.sh` reads `/v1/info` and `/v1/spec` from a running Desktop API server, saves a snapshot in `upstream-spec/`, and reports added, removed, and changed operations, schemas, and other OpenAPI fields.
- `scripts/desktop_upstream.py diff` compares saved snapshots or two running servers (`--reference-url`).
- `.github/workflows/upstream-drift.yml` checks for newer Beeper Desktop releases weekly and opens or updates an issue when a newer version is found.
- Python unit tests run in CI, and a Rust test verifies that `APP_VERSION` matches the workspace package version.

### Fork build fixes and packaging

- Moved test modules so Clippy's `items_after_test_module` lint passes in `beeper-ui`.
- Removed an unnecessary slice conversion in `src/main.rs` for Clippy's `unnecessary_as_slice` lint.
- Added a release workflow for tagged testing builds.
- Added a native Fedora 45 build job to the release workflow. The Fedora archive is compiled inside a Fedora 45 container with Fedora's toolchain and libraries (`gcc`, `mold`, `alsa-lib-devel`, `libxkbcommon-devel`, `wayland-devel`).
- Added Fedora build instructions to `README.md`.

## Verification

- Fork CI run `52814552985` passed in full: Python checks, `cargo fmt --all --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, and `cargo test --locked --workspace -- --nocapture`.
- Local smoke test with the built debug binary verified demo server startup, `/v1/info`, `/v1/spec`, spec sync with no differences, private file modes, forged-Host rejection, CORS restrictions, and security headers.

## Known limitations

- SQLCipher/OS keyring storage for secrets is not included yet; the database remains plaintext SQLite with hardened file permissions.
- BrowserAuth hardening, import consent UI, and the remaining security-plan PRs are not included yet.
- The bundled OpenAPI template still corresponds to upstream `4.3.308`; syncing the live 4.3.462 Desktop API spec is a follow-up step.
- No built-in TLS termination.
- These binaries are unsigned testing artifacts. Check the published `SHA256SUMS` before use.

## Downloads

Each release archive contains the binary, this changelog, `LICENSE`, and `NOTICE`.

- Linux (generic, Ubuntu-built): `beeper-rs-4.3.308-testing.2-linux-x86_64.tar.gz`
- Fedora 45 (native): `beeper-rs-4.3.308-testing.2-fedora-x86_64.tar.gz`
- Windows: `beeper-rs-4.3.308-testing.2-windows-x86_64.zip`
- Checksums: `SHA256SUMS`

Run `./beeper-rs --demo` or `beeper-rs.exe --demo` for an offline test account. Use `--data-dir` to choose an isolated data folder.
