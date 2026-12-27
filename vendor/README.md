# OxyPortal sources

Source revision [crisprintsstuff/OxyPortal@d47e7d3400e5](https://github.com/crisprintsstuff/OxyPortal/tree/d47e7d3400e5932abd1f6261c8b6d18d106878f0) from the v1 package integration.
Copyright 2026 OxyPortal Contributors and OxyLayer Contributors.
Upstream offers MIT or Apache-2.0. We use the [MIT license](../LICENSE-MIT)
for these copies. The standalone packages carry the notice in LICENSE-MIT.
The worker embeds the same notice, available with `--license`.

- `portal-wire` and `portalapp` are copies of the corresponding upstream
  crates, including the CLI and format tests. Their Rust files are unchanged.
  The packer manifest spells out the upstream workspace version so it
  stays independent of OxyLayer releases.
- `../crates/oxylayer-tool`, its session test, the shared app entry points and
  the desktop smoke test in this repository adapt the same revision.

The [minimum host tested in CI](https://github.com/crisprintsstuff/OxyPortal/tree/2a6942bd59835fba5486e6b8fd6c25f059a10101)
uses the same wire and package implementations and supports prerelease discovery.
The packer crate's own version is independent of the minimum host version.

Refresh both crates from one reviewed revision. Check the exact egui version,
workspace dependencies and licenses, update the host smoke test pin and
Cargo.lock together, then rehearse all platforms. Keep format and wire changes
upstream. See [release verification](../docs/portalapp.md).
