# Packaging

This folder holds the packaging assets of the `beeper-rs` testing variant. The hardened deployment guide is
[`docs/security.md`](../docs/security.md). The security policy is [`SECURITY.md`](../SECURITY.md).

The release binaries are unsigned. Check the `SHA256SUMS` file of a release before you install it.

## systemd

`systemd/beeper-rs.service` is a hardened **user** unit for the headless Desktop API server. It does not need
root.

```bash
mkdir -p ~/.config/systemd/user
cp packaging/systemd/beeper-rs.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now beeper-rs.service
systemctl --user status beeper-rs.service
```

Check the sandbox with `systemd-analyze security beeper-rs.service`. The unit runs the binary from
`~/.local/bin/beeper-rs`. Change the `ExecStart` path if you installed it elsewhere, and add `--data-dir` if
the data folder is not the default.

The unit binds the API to loopback and keeps the data folder and the single-instance socket as the only
writable paths. It drops capabilities, blocks new privileges, and makes the filesystem read-only. See
[`docs/security.md`](../docs/security.md) for the meaning of each directive and for the order in which to
relax them if the service does not start.

## Other Formats

Flatpak, RPM, DEB, Windows MSI, and macOS `.app`/`.dmg` packaging are not included yet. They are on the
distribution roadmap. The release workflow builds Linux, native Fedora, and Windows binaries with a
`SHA256SUMS` file.
