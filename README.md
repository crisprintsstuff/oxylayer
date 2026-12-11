# OxyLayer

OxyLayer is an open-source, layered image editor for Windows, Linux, and macOS,
written in Rust.

- Select, rename, hide, and reorder raster layers. Paint or erase with adjustable
  size and opacity, and undo or redo layer edits and strokes.
- Preview color adjustments, focus blur, and a vignette while preserving
  the source layers.
- Open supported images or editable `.oxy` projects. Save layers and effect
  settings together, then export the visible canvas as PNG.

## Run OxyLayer

Install Rust with [rustup](https://rustup.rs/). The repository pins the
toolchain. On Linux, use a graphics driver and a working X11 or Wayland
session with a desktop file chooser.

```bash
cargo run --locked -p oxylayer-app
```

Download published packages from [GitHub Releases](https://github.com/crisprintsstuff/oxylayer/releases)
and verify them against `SHA256SUMS.txt`.

## Projects and exports

Use the **File** menu to start a transparent canvas, open a project or an
image, save an editable project, or export PNG. Supported image inputs are
PNG, JPEG, WebP, TIFF, and BMP. Opened images keep their transparency and
start as a single layer. **Save As** writes a separate `.oxy` project. The
title bar marks unsaved changes. When leaving an edited project, choose
**Save**, **Discard**, or **Cancel**. **File → Recent Projects** remembers the
last eight opened or saved `.oxy` projects on this device.

Use **View → Fit Canvas** to center the image in the space between the
visible panels, and **100% Zoom** to view one image pixel per screen pixel.
Use **View → Layers** and **View → Effects** to reopen either panel. On
macOS, File and View are in the system menu bar.

| Action | Windows and Linux | macOS |
| --- | --- | --- |
| New | Ctrl+N | Command+N |
| Open | Ctrl+O | Command+O |
| Save | Ctrl+S | Command+S |
| Save As | Ctrl+Shift+S | Command+Shift+S |
| Export PNG | Ctrl+E | Command+E |
| Pan canvas | Space+drag or middle-button drag | Space+drag or middle-button drag |
| Zoom canvas | Scroll wheel | Scroll wheel |

## Repository

The workspace separates the desktop editor, layer compositor, brush engine,
image filters, vector geometry, and project I/O. See the
[contributor guide](CONTRIBUTING.md) for testing and release steps, and the
[changelog](CHANGELOG.md) for changes by version.

## License

Licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your
option.
