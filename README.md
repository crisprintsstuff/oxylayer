# OxyLayer

OxyLayer is an open-source, layered image editor for Windows, macOS, and Linux, written in Rust. Place photos, arrange layers directly on the canvas, paint, and save your work as an editable `.oxy` project or export a PNG.

![OxyLayer arranging a mountain illustration under the Viewfinder frame](docs/images/editor.jpg)

The Arrange workflow below is in the development build. The packaged 0.1.1 release predates these changes.

- [Release notes](docs/releases/v0.1.1.md) and [changelog](CHANGELOG.md)
- [Contributor guide](CONTRIBUTING.md), [agent instructions](AGENTS.md), and [clean-room guidelines](docs/CLEAN_ROOM.md)

## Download

Get OxyLayer from [GitHub Releases](https://github.com/crisprintsstuff/oxylayer/releases/latest). Starting with 0.1.1, each release includes these packages and `SHA256SUMS.txt`.

| Platform | Packages |
| --- | --- |
| Windows 10/11 x64 | Run Setup or extract the portable ZIP and open `OxyLayer.exe`. |
| macOS 11 or later, Apple Silicon and Intel | Open the universal DMG and drag OxyLayer to Applications. The app is ad-hoc signed. |
| Linux x86-64 | Extract the portable tarball and run `oxylayer`, or install the Flatpak bundle. |

```sh
flatpak install --user ./OxyLayer-0.1.1-linux-x86_64.flatpak
flatpak run io.github.crisprintsstuff.OxyLayer
```

OxyStudio builds with OxyLayer in **Apps** can install and update it from the official releases. On Windows that uses Setup. On macOS and Linux it uses the DMG and portable tarball, respectively. [OxyStudio](https://github.com/crisprintsstuff/OxyStudio)

## Quick start

1. In the Viewfinder sample, choose **Replace…** to put your own image in the selected placeholder. The frame and ring stay above it. To start from scratch, use **File → New** for a transparent or solid canvas, or **File → Open** for an existing image or project.
2. Choose **File → Place Image…**, drop a file, or paste a clipboard image to add it above the selected layer. OxyLayer supports PNG, JPEG, WebP, TIFF and BMP files.
3. Use **Arrange** to drag the artwork, resize with any square handle or rotate with the round handle. The inspector offers precise position, proportional size, rotation, flips and alignment. The original pixels stay intact as you arrange.
4. Add a layer with **+**, switch to **Brush** and choose a color, or sample from the rendered canvas with **Eyedropper**. Brush size is measured in layer pixels.
5. **Save As** preserves layers and effects in an `.oxy` project. **Export PNG** renders the full canvas without selection handles.

## Editor

- **Layers** shows previews in stacking order. Drag a name to reorder, double-click to rename or right-click for layer actions. Click the circle to change visibility or the padlock to prevent editing. Drag the opacity value or click to type a percentage.
- **Arrange** selects the top visible unlocked layer with a nontransparent pixel at the pointer. Use the Layers panel to select empty layers. Hold Alt (Option on macOS) to bypass snapping. Escape cancels a drag. Large canvases preview at reduced resolution during a drag and return to full resolution on release.
- **Inspector** follows the active tool. Effects and Color Adjustments affect the entire composition. Undo and redo cover strokes, layer edits, transforms and effects together.
- **View** offers Fit Canvas, 100% Zoom and controls to reopen Layers or Inspector. **File → Recent Projects** remembers the last eight opened or saved projects locally.

| Action | Windows and Linux | macOS |
| --- | --- | --- |
| New | Ctrl+N | Command+N |
| Open | Ctrl+O | Command+O |
| Place Image | Ctrl+Shift+P | Command+Shift+P |
| Paste image | Ctrl+V | Command+V |
| Arrange / Brush / Eraser / Eyedropper | V / B / E / I | V / B / E / I |
| Nudge 1 px / 10 px | Arrows / Shift+arrows | Arrows / Shift+arrows |
| Brush size | [ and ] | [ and ] |
| Duplicate layer | Ctrl+J | Command+J |
| Rename / delete layer | F2 / Delete | F2 / Delete |
| Undo / redo | Ctrl+Z / Ctrl+Shift+Z | Command+Z / Command+Shift+Z |
| Save | Ctrl+S | Command+S |
| Save As | Ctrl+Shift+S | Command+Shift+S |
| Export PNG | Ctrl+E | Command+E |
| Pan canvas | Space+drag or middle-button drag | Space+drag or middle-button drag |
| Zoom canvas | Scroll wheel | Scroll wheel |

## Build from source

Install Rust with [rustup](https://rustup.rs/). The repository pins the toolchain. On Linux use an X11 or Wayland session, a graphics driver, and a desktop file chooser.

```sh
cargo run --locked -p oxylayer-app
cargo test --locked --workspace
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the CI checks and release workflow. Licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
