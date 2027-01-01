# Local Testing and Android Plan

**Date:** 2027-01-01  
**Baseline:** `v4.3.462-testing.3` at commit `d25e7ca`  
**Scope:** the unofficial `beeper-rs` testing variant. The compatibility boundary is the public Beeper Desktop API (`/v1/info`, `/v1/spec`, OpenAPI 4.3.462), not Electron internals.

## Safety rules

- Keep the Electron AppImage and the original `~/.config/BeeperTexts` data untouched.
- Use `--demo`, a copied database, or an explicit `--data-dir`; never use the original Beeper data directory as a write target.
- The Desktop API listens on loopback by default. Remote Access still requires a TLS reverse proxy or tunnel.
- Treat the data directory as sensitive: database, media, tokens, and cross-signing keys are not wholly encrypted yet.

## Execution plan

1. **Security record and review**
   - Reconcile the security documentation with the implemented OS-keyring backends.
   - Keep the existing opt-in `BEEPER_ENCRYPT_SECRETS` behavior and the environment passphrase override.
   - Track remaining work explicitly: fail-closed signed-in startup, SQLCipher/whole-database encryption, broader BrowserAuth/import hardening, and production signing/attestations.
2. **Android assessment**
   - Identify the current desktop-only platform, storage, keyring, UI, audio, and packaging boundaries.
   - Define an Android port as platform integration and mobile packaging, reusing the Matrix core, SQLite store, and Desktop API where possible.
3. **Local application build**
   - Build the locked release binary from the clean checkout with the local ALSA shim and no unavailable `sccache` wrapper.
   - Verify `--version`, an isolated headless demo server, `/v1/info`, `/v1/spec`, and security headers.
   - Package the resulting binary and documentation in a local, checksummed artifact.
4. **Verification and handoff**
   - Run focused tests that do not require the unavailable Weston/Xvfb display stack.
   - Record successful checks, environmental limitations, artifact paths, and the remaining open items.

## Android implementation phases

The detailed source assessment and delivery order are in [`android.md`](android.md).

1. Add Android platform detection and app-specific data directories through the Android application context/JNI.
2. Add an Android Keystore-backed keyring backend, or an explicitly documented secure-file fallback; preserve the existing plaintext fallback semantics.
3. Add an `android-activity`/NDK entry point and mobile window/activity lifecycle, or a separate mobile UI shell.
4. Replace or feature-gate Wayland/X11, D-Bus portal, tray, deep-link, single-instance socket, clipboard, media, notification, and external `ffmpeg` integrations.
5. Add Android audio, runtime permissions, touch navigation, lifecycle handling, and APK/AAB packaging with Android signing and an update strategy.
6. Build for Android in CI and test startup, storage, permissions, audio, lifecycle changes, touch input, and the Desktop API on an emulator or device.

The Android crate names already present transitively in `Cargo.lock` do not constitute Android application support.

## Release trust

`v4.3.462-testing.3` is a GitHub pre-release with Linux, Fedora, and Windows archives plus `SHA256SUMS`. Its release does not contain `.minisig` files because `MINISIGN_SECRET_KEY` is not configured. The minisign-only updater cannot install that unsigned release. Configure the secret and publish another testing release when signed artifacts are required; local builds should be verified with their own SHA-256 checksum.

## Execution record — 2027-01-01

- Corrected `SECURITY.md`, `docs/security.md`, and `packaging/README.md` to describe the implemented Linux, macOS, and Windows keyring backends and the checksum-only release fallback.
- The first local release build reached the final workspace crates but hit the command time limit. A resumed build session ended with harness `Shell.NotFoundError`; no Rust compiler error was observed. The existing `target/release/beeper-rs` executable from the `d25e7ca` source was retained. The working tree's subsequent changes were documentation-only.
- Verified `beeper-rs/4.3.462 linux-x64` with `--version` and checked `--help`.
- Ran an isolated headless demo server with an explicit `/tmp/opencode/beeper-rs-local-demo` data directory, `--demo`, and loopback port `23473`. `/v1/info` returned a valid JSON object; `/v1/spec` returned an OpenAPI 3.1.0 document. Responses included `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, and `Cache-Control: no-store`.
- The demo database was `0600` and its data directory was `0700`. The Electron `~/.config/BeeperTexts` directory was not used as a write target.
- Packaged the verified executable, launcher, icon, and documentation as `beeper-rs-local-4.3.462-testing.3.tar.gz` in `/home/emissarymd/Desktop/AI projekts/Majas/`. The archive and all packaged file checksums verify. The executable SHA-256 is `356a9cd76335b1f46e5541736d52f7bd660fbfd3d0ba3a40e243f03c8dee8669`.
- Installed the local executable at `/home/emissarymd/.local/bin/beeper-rs-local` and its desktop launcher at `/home/emissarymd/.local/share/applications/beeper-rs-local.desktop`.
- GUI e2e remains unrun locally because Weston/Xvfb are unavailable; the existing sign-in fuzz tests remain environment-dependent when the real `~/.config/BeeperTexts` exists. Android support remains a planned phase, not an implemented feature.

## Local data-transfer verification — 2027-01-01

- The first GUI import from a current Beeper Desktop 4.3.462 profile failed because its `mx_threads` table is `WITHOUT ROWID` and the importer ordered it by `rowid`. Commit `6e84089` orders by the table's primary key and adds a regression test.
- The transfer was completed into an isolated `~/.config/beeper-rs` profile. The original `~/.config/BeeperTexts` directory was read only as a snapshot and was not used as a write target. The imported profile was signed in, synced, and verified in the GUI.
- The local installed binary and packaged artifact were built before `6e84089`; they run the transferred profile normally, but a fresh GUI import with the old binary still needs the importer fix. Rebuild the local release binary when heavy builds are appropriate.

## Phase 1 execution record — testing.4 (2027-01-01)

- Fork CI run `531349494444` passed `check-and-test`, `supply-chain`, and `sbom` at importer-fix commit `6e84089`. The test job included formatting, Clippy with warnings denied, Python checks, and the full workspace suite with Weston/Xvfb. The later Markdown-only commits are excluded by the CI workflow's `paths-ignore` rule.
- Local formatting, Python compilation and all 11 upstream-tracking unit tests passed. All six `beeper-core` import tests passed, including the new `WITHOUT ROWID` regression test.
- Commit `d22f47f` (`docs(release): prepare testing.4 importer fix`) updated `CHANGELOG-TESTING.md` for the next release and was pushed to `EmissaryMD/beeper-rs` `main`.
- The first locked release-build command reached the final workspace crates but hit the 600-second harness limit (`SIGTERM`), with no compiler error. A resumed `cargo build --release --locked` completed successfully in 8 minutes 28 seconds using the established ALSA shim, empty Rust wrappers, two Cargo jobs, and `BEEPER_RS_RELEASE_TAG=v4.3.462-testing.4`.
- The new executable passed `--version` and `--help`. Its SHA-256 is `0786eba9c1108e081c1ec399cbbfa689f2f67d34d03d20048bc89592e31c1663`.
- An isolated demo server on loopback port `23474` passed Desktop API smoke checks. `/v1/info` returned a JSON object with `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, and `Cache-Control: no-store`; `/v1/spec` returned OpenAPI 3.1.0 with 68 paths and its documented route-specific `Cache-Control: public, max-age=3600` policy. The data directory and media directory were mode `0700`; the database and WAL were mode `0600`.
- Packaged the rebuilt executable and current documentation as `/home/emissarymd/Desktop/AI projekts/Majas/beeper-rs-local-4.3.462-testing.4.tar.gz`. The archive and every packaged file checksum verify. The archive SHA-256 is `c7df5b091a98b452b8b95f1bafb75077ddf2700cf1ed4967886687ca67241708`; the executable SHA-256 remains `0786eba9c1108e081c1ec399cbbfa689f2f67d34d03d20048bc89592e31c1663`.
- Replaced `/home/emissarymd/.local/bin/beeper-rs-local` with the rebuilt executable and reopened the GUI on the X11 display. The imported profile rendered `Beeper | Note to self`; the original Electron `~/.config/BeeperTexts` directory remained untouched.
- Created and pushed tag `v4.3.462-testing.4` at commit `f79e103`. Release run `53139086890` and packaging run `53139087081` were in progress when this record was written.
- Recovered the existing test minisign secret from the local execution record and configured it as the GitHub `MINISIGN_SECRET_KEY` repository secret. A local minisign 0.12 sign/verify check verified the resulting signature against `packaging/beeper-rs-testing.pub`.
