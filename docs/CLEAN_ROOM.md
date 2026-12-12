# Clean-room development

OxyLayer is an independent image editor. Use public format specifications,
documented APIs, and original test fixtures. Keep UI, icons, and artwork
original or use assets whose licenses permit redistribution. Preserve
attribution and record the source and license of any borrowed asset.

For interoperability, cite public documentation and explain the behavior
verified with your own files. Avoid proprietary source, decompiled code,
leaked material, and copyrighted product assets. Code contributions follow
the project's MIT or Apache-2.0 licensing.

## Design & Typography

The typefaces come from [epaint_default_fonts 0.37.0](https://docs.rs/epaint_default_fonts/0.37.0/epaint_default_fonts/). OxyLayer uses the unmodified Ubuntu Light and Hack Regular font bytes. Their [Ubuntu Font Licence](licenses/Ubuntu.txt) and [Hack license notices](licenses/Hack.txt) are also available under **Font licenses** in the Text inspector.

[HarfRust](https://docs.rs/harfrust/0.12.0/harfrust/) shapes the text. [ttf-parser](https://docs.rs/ttf-parser/0.25.1/ttf_parser/) reads glyph outlines. [tiny-skia](https://docs.rs/tiny-skia/0.11.4/tiny_skia/) renders those outlines and the existing kurbo paths. The mountain artwork in the typography screenshot was generated locally with an original Rust fixture. The title, caption and gradient disc were created in OxyLayer.
