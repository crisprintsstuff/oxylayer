# Working on OxyLayer

OxyLayer is a local, layered image editor in Rust. Start with
[CONTRIBUTING.md](CONTRIBUTING.md) for development, CI, and release steps.

- Work on a focused branch. Sign off commits with `git commit -s` and open a
  pull request against `main`. A maintainer merges, tags, and publishes.
- Use original UI, fixtures, and assets. Use public specifications for
  interoperability and document sources in [docs/CLEAN_ROOM.md](docs/CLEAN_ROOM.md).
  Keep dependencies and assets compatible with the project's licenses.
- Preserve editable layers and effects when saving. Write project files
  atomically and exercise older projects when changing the format. Use the
  canvas renderer as the source for flattened exports.
- Keep the editor and project files local. Maintain a clear distinction
  between native projects and image exports, and surface file errors in the
  editor.
- Keep the document, brush, filter, vector, and I/O crates independent of the
  windowing layer. Add focused regression tests for behavior changes.
- Run the locked checks in [CONTRIBUTING.md](CONTRIBUTING.md). Exercise changed
  desktop controls on a real or virtual display and record what you verified.
- Update the README and changelog for user-facing changes. Keep release
  metadata, notes, package names, and checksums aligned.
