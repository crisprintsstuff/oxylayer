# OxyPortal release packages

OxyLayer publishes standalone installers and portable builds as before.
The same release also ships these optional packages. Replace `<version>` with
the workspace version, including any prerelease suffix, without the tag's `v`.

| Host platform | Release asset |
| --- | --- |
| Windows x64 | `oxylayer-<version>-windows-x86_64.portalapp` |
| Linux x86-64 | `oxylayer-<version>-linux-x86_64.portalapp` |
| macOS Intel and Apple Silicon | `oxylayer-<version>-macos-universal.portalapp` |

## Build locally

Use the pinned Rust toolchain. For Linux x86-64, from the repository root run

```bash
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
cargo build --locked --profile dist -p oxylayer-tool
bash packaging/portalapp/pack.sh "$version" linux-x86_64 target/dist/oxylayer-tool
```

For Windows use Git Bash, build with `--target x86_64-pc-windows-msvc`
and pass `windows-x86_64 target/x86_64-pc-windows-msvc/dist/oxylayer-tool.exe`
after the version. On macOS follow the [universal build steps](../.github/workflows/release.yml)
to combine both targets with lipo, verify the architectures, ad-hoc sign
and verify the signature before packaging. Adjust worker paths if using a
custom Cargo target directory.

The helper checks `OxyLayer <version> portal-v1` and runs the upstream
`portalapp pack` and `portalapp inspect`. The manifest must report format 1,
tool ID `oxylayer`, the workspace version, matching target, protocol `v1`
and minimum host `0.0.1-alpha.1`. The manifest digest covers the enclosed
worker. The release checksum covers the entire archive.

## Rehearsal and release checks

Run **Release packages** on the branch. Check the **release-assets** artifact
contains all five standalone downloads, the three files above and
`SHA256SUMS.txt`. Run `sha256sum -c SHA256SUMS.txt` in the extracted directory.
A missing asset, failed inspection or failed smoke test blocks staging.
Only the published release event attaches files to the matching OxyLayer
`v<version>` tag. This includes stable releases and prereleases. Drafts and
tags containing build metadata (`+`) are skipped. Use the public
`crisprintsstuff/oxylayer` repository (1447762560). The owner (3594146)
must author the release. Only the owner or GitHub Actions (41898282)
can upload packages. The attachment job checks the publisher and compares
the digests of the uploaded packages with the staged files.

For example, `v0.2.0-alpha.1` produces
`oxylayer-0.2.0-alpha.1-linux-x86_64.portalapp`. The manifest and Start reply
carry `0.2.0-alpha.1`. The worker reports `OxyLayer 0.2.0-alpha.1 portal-v1`.
On PRs and manual runs the Linux job builds that example in a temporary
source tree, installs it in the pinned minimum host and checks restart.
Its test archive stays outside the release staging directory.

Linux CI runs the standalone app and opens the built archive in a pinned
OxyPortal under Xvfb with isolated data. It verifies the installed bytes,
rendering and restart. Review the **editor-screenshots** artifact. For each
platform also check the following before announcing a release.

1. Compare the package checksum with the trusted release. Open the local file
   in OxyPortal 0.0.1-alpha.1 or newer. Cancel first and check that the
   installed version is unchanged. Review the file and version, then choose
   **Trust and install** for the verified build. This runs native code with
   your permissions. Local installation works without release discovery.
2. Open a copy of an older project, drop an image, paint, undo and redo.
   Switch to Library and back. Save As, reopen and export. Check both the
   editable layers and the flattened result.
3. Edit two tabs and cancel closing with an unsaved change. Confirm both
   tabs remain available. Check recovery in a disposable profile after an
   interrupted session. Restart offline and check preferences persist.
4. Launch standalone OxyLayer independently. Verify that its preferences
   and recovery copies are separate. Try projects wider than 2048 pixels
   at launch on a device that supports them.
