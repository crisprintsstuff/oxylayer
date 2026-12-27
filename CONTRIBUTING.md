# Contributing to OxyLayer

## Build and check

Install Rust through rustup. This repository pins the same toolchain for
development and CI. On Linux use a working X11 or Wayland session, a graphics
driver, and a desktop file chooser. Linux CI installs these native development
packages:

```bash
sudo apt-get install libgl1-mesa-dev libwayland-dev libxkbcommon-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev
```

Run the checks before opening a pull request:

```bash
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo run --locked -p oxylayer-app
```

Exercise changed editor controls and include screenshots for visual changes.
For file handling, use original fixtures and try an open, edit, save, reopen,
and export round trip.

## OxyPortal integration

Keep editor behavior in `oxylayer-app`'s library. The native launcher creates
the window. `oxylayer-tool` adapts the editor to OxyPortal and reserves stdout
for protocol frames. Send diagnostics to stderr. Keep recovery and preferences
separate from standalone data. See the [upstream source record](vendor/README.md)
and [packaging and test instructions](docs/portalapp.md).

## Pull requests

Use a feature branch and open a focused pull request against `main`. Explain
why the change is needed and record the platforms and interactions verified.
Sign off every commit with `git commit -s` under the
[Developer Certificate of Origin](https://developercertificate.org/).

The **CI** workflow provides **fmt + clippy**, **test (ubuntu-latest)**,
**test (windows-latest)**, and **test (macos-latest)**. Require these check names
when configuring the ruleset for `main`.

Contributions are licensed under MIT or Apache-2.0 at your option. Follow
the [clean-room guidelines](docs/CLEAN_ROOM.md) for interoperability and assets.
Update the README and changelog when behavior changes.

## Releases

1. Prepare a release PR with the new semantic version in `Cargo.toml` and
   `Cargo.lock`. Update the changelog and add `docs/releases/v<version>.md`
   with exact filenames and tester instructions. Update the version, download
   and upgrade text in the README and remove its "(development build)" labels.
   Add a dated entry at the top of the releases in the Flatpak
   `metainfo.xml`, and set the default `AppVersion` in
   `packaging/windows/oxylayer.iss`. **Release packages** checks the last two.
2. Run **CI** and rehearse packaging with **Release packages** on the release
   branch. The Linux job also exercises a temporary prerelease without
   publishing it. The rehearsal stores packages and SHA256SUMS.txt as workflow
   artifacts.
3. After checks pass, a maintainer merges the PR and the repository owner
   publishes the GitHub release from the merged commit on `main`, using the matching
   `v<version>` tag. Mark versions with a SemVer suffix as prereleases.
   Omit build metadata. See the [publisher checks](docs/portalapp.md).
4. The published release triggers **Release packages**. It validates the tag,
   builds Windows Setup and a portable ZIP, Linux tarball and Flatpak
   packages, and a universal macOS DMG. It also builds and inspects three
   OxyPortal packages. It checks installed Windows Setup, Flatpak and Linux
   OxyPortal packages, then attaches all eight downloads with SHA-256
   checksums. Check the public downloads before announcing it.
