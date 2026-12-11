# OxyLayer

OxyLayer is an open-source, layered image editor for Windows, macOS, and Linux, written in Rust. Paint and erase on raster layers, preview effects, and save your work as an editable `.oxy` project or export a PNG.

![OxyLayer showing the layer stack, Brush settings and effects beside the canvas](docs/images/editor.jpg)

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

1. Open a PNG, JPEG, WebP, TIFF, or BMP from **File → Open**. The image starts as one layer and keeps its transparency.
2. Add a raster layer with **+** next to the project name. Select the layer and use **Brush** or **Eraser** with the toolbar’s size and opacity controls.
3. Use **File → Save As** to save the editable layers and effects in an `.oxy` project. Use **File → Export PNG** to export the composited canvas.

## Editor

- **Layers** lets you select, rename, hide, and reorder raster layers. Undo and redo apply to layer edits and strokes.
- **Effects** previews a vignette and focus blur. **Color Adjustments** provides exposure, brightness, contrast, saturation, and temperature controls.
- **View** offers **Fit Canvas**, **100% Zoom**, and controls to reopen Layers or Effects. Fit Canvas uses the space between the visible panels.
- **File → Recent Projects** remembers the last eight opened or saved projects locally. The title marks unsaved changes and the editor offers **Save**, **Discard**, or **Cancel** when leaving an edited project.

| Action | Windows and Linux | macOS |
| --- | --- | --- |
| New | Ctrl+N | Command+N |
| Open | Ctrl+O | Command+O |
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
