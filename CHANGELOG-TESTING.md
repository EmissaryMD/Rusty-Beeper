# Beeper-RS Testing Variant — Changelog

**Release:** `v4.3.462-testing.1`

**Status:** Pre-release testing variant — not for daily production use

**Base:** unofficial `beeper-rs` 4.3.462 (upstream commit `7e86677`)

**Fork:** https://github.com/EmissaryMD/beeper-rs

> **Testing variant notice:** This is an independent, unofficial pre-release build. It is not Beeper Desktop, is not affiliated with or endorsed by Beeper Inc. or Automattic Inc., and is signed with a test minisign key. The app checks this fork's GitHub releases for newer testing releases and installs one only after its minisign signature and `SHA256SUMS` line verify against the embedded test key. Keep the official Beeper Desktop app installed as a fallback, and test with `--demo` or copied data before using a real account.

## What this release is

This testing variant is built from the `EmissaryMD/beeper-rs` fork. It combines the security-hardening work, upstream Beeper Desktop tracking tools, and build fixes from the fork's `main` branch into downloadable Linux, native Fedora 45, and Windows binaries.

## Differences from the original Beeper Desktop app

- **Implementation:** Native Rust desktop app (`beeper-rs`, iced + wgpu) instead of the official Electron/TypeScript Beeper Desktop app.
- **Installation and updates:** Standalone Linux, native Fedora 45, and Windows archives built from source in this fork. No installer, package repository, or app store listing. The app self-updates from this fork's GitHub releases: it checks for a newer testing release, verifies the minisign signature and `SHA256SUMS` against the embedded test key, and replaces its own binary.
- **Data storage:** Uses its own isolated data folders (`beeper-rs` and `beeper-rs-demo`). It does not write to the original Beeper Desktop `BeeperTexts` folder. Importing copied data from Beeper Desktop is optional.
- **Sign-in:** Email sign-in only. "Continue with Google" is not available.
- **Version tracking:** This build tracks the Desktop API contract and is reconciled with the official Beeper Desktop 4.3.462 Desktop API specification (captured live and stored in `upstream-spec/`).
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

### Beeper Desktop 4.3.462 spec sync

- Captured the live Desktop API of the official Beeper Desktop 4.3.462 (`/v1/info` and `/v1/spec`) from an isolated profile and stored the snapshot in `upstream-spec/` (`openapi.json`, `info.json`, `metadata.json`).
- Updated the bundled OpenAPI document (`crates/beeper-api/assets/openapi.json`) to the 4.3.462 specification, keeping the base-URL placeholders empty so the server injects the loopback address.
- The 4.3.462 specification keeps the same 68 paths and 5.0.0 API version; it refines descriptions, parameter nullability, and schema properties (for example `Chat.merge`, `Chat.mergedIntoChatID`, `Message.fullTitle`, `AttachmentCapabilities.viewLimitedTypes`, and `LoginInputField` validation fields). No operations were added or removed.
- Bumped the workspace package version and `APP_VERSION` to `4.3.462`; `/v1/info`, the `X-Beeper-Desktop-Version` header, and the CLI version report follow automatically.

### Fork build fixes and packaging

- Moved test modules so Clippy's `items_after_test_module` lint passes in `beeper-ui`.
- Removed an unnecessary slice conversion in `src/main.rs` for Clippy's `unnecessary_as_slice` lint.
- Added a release workflow for tagged testing builds.
- Added a native Fedora 45 build job to the release workflow. The Fedora archive is compiled inside a Fedora 45 container with Fedora's toolchain and libraries (`gcc`, `mold`, `alsa-lib-devel`, `libxkbcommon-devel`, `wayland-devel`).
- Added Fedora build instructions to `README.md`.

### Self-update of the testing variant (roadmap 3b)

- The app checks the fork's GitHub releases for a newer testing release (`v<version>-testing.<n>` tags only, drafts excluded), and offers it in a toast with **Install and restart** and **Skip this version** buttons. A silent check runs at boot when the last check is older than a day; the check time and the skipped release live in `update-state.json` in the data folder.
- The updater lives in `crates/beeper-core/src/update.rs`: it verifies the release's minisign signature against the test public key embedded in the binary (`packaging/beeper-rs-testing.pub`, the same key the release workflow signs with), checks the `SHA256SUMS` line, extracts the binary from the archive, and replaces the running executable atomically (rename on Linux; move-aside-then-rename on Windows, where a running executable cannot be renamed over). The demo never reaches the network, so it does not check.
- The CLI mirrors it: `beeper-rs update` checks and names the newer release, `beeper-rs update --apply` installs it. `--api` points the check at another releases endpoint, for the tests.
- The build records its release tag (`BEEPER_RS_RELEASE_TAG` in the release workflow, else `git describe`), so a build from a testing tag knows its own version and offers only newer ones.
- The Help menu carries Desktop's "Check for Updates" item, which beeper-rs had left out.

## Verification

- The bundled OpenAPI document was re-synced from the live 4.3.462 Desktop API and `scripts/desktop_upstream.py diff` against the captured snapshot reports no differences; the Python upstream-tracking unit tests pass.
- `cargo fmt --all --check` and `cargo clippy --locked --workspace --all-targets -- -D warnings` pass.
- Local test suite: `beeper-core` 225 passed, `beeper-api` 45 passed, `beeper-ui` 705 passed / 2 ignored, CLI integration 13 passed. The GUI end-to-end test is skipped locally because `weston` is not installed; it runs in the fork CI.

## Known limitations

- SQLCipher/OS keyring storage for secrets is not included yet; the database remains plaintext SQLite with hardened file permissions.
- BrowserAuth hardening, import consent UI, and the remaining security-plan PRs are not included yet.
- No built-in TLS termination.
- These binaries are testing artifacts signed with a test minisign key. The updater verifies every release
  against the embedded test key before it installs; check the published `SHA256SUMS` and the `.minisig`
  signature yourself too, before using a release by hand.

## Downloads

Each release archive contains the binary, this changelog, `LICENSE`, and `NOTICE`.

- Linux (generic, Ubuntu-built): `beeper-rs-4.3.462-testing.1-linux-x86_64.tar.gz`
- Fedora 45 (native): `beeper-rs-4.3.462-testing.1-fedora-x86_64.tar.gz`
- Windows: `beeper-rs-4.3.462-testing.1-windows-x86_64.zip`
- Checksums: `SHA256SUMS`; each artifact also carries a `<artifact>.minisig` signature

Run `./beeper-rs --demo` or `beeper-rs.exe --demo` for an offline test account. Use `--data-dir` to choose an isolated data folder.
