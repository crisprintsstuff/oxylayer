# Clean-room development

OxyLayer is an independent image editor. Use public format specifications,
documented APIs, and original test fixtures. Keep UI, icons, and artwork
original or use assets whose licenses permit redistribution. Preserve
attribution and record the source and license of any borrowed asset.

For interoperability, cite public documentation and explain the behavior
verified with your own files. Avoid proprietary source, decompiled code,
leaked material, and copyrighted product assets. Code contributions follow
the project's MIT or Apache-2.0 licensing.

## OxyPortal

The [package format](https://github.com/crisprintsstuff/OxyPortal/blob/d47e7d3400e5932abd1f6261c8b6d18d106878f0/docs/formats/portalapp.md),
[worker protocol](https://github.com/crisprintsstuff/OxyPortal/blob/d47e7d3400e5932abd1f6261c8b6d18d106878f0/docs/rfcs/0002-tool-packages.md)
and [portable package RFC](https://github.com/crisprintsstuff/OxyPortal/blob/d47e7d3400e5932abd1f6261c8b6d18d106878f0/docs/rfcs/0003-portalapp.md)
document the host contract. We reuse the public Rust implementations under
the MIT option. See the [revision and license](../vendor/README.md).
The Linux smoke test installs our own worker and renders the editor's original
sample artwork.

## Design & Typography

The typefaces come from [epaint_default_fonts 0.37.0](https://docs.rs/epaint_default_fonts/0.37.0/epaint_default_fonts/). OxyLayer uses the unmodified Ubuntu Light and Hack Regular font bytes. Their [Ubuntu Font Licence](licenses/Ubuntu.txt) and [Hack license notices](licenses/Hack.txt) are also available under **Font licenses** in the Text inspector.

[HarfRust](https://docs.rs/harfrust/0.12.0/harfrust/) shapes the text. [ttf-parser](https://docs.rs/ttf-parser/0.25.1/ttf_parser/) reads glyph outlines. [tiny-skia](https://docs.rs/tiny-skia/0.11.4/tiny_skia/) renders those outlines and the existing kurbo paths. The mountain artwork in the typography screenshot was generated locally with an original Rust fixture. The title, caption and gradient disc were created in OxyLayer.

## Print resolution

The [PNG specification, physical pixel dimensions](https://www.w3.org/TR/png-3/#11pHYs) defines pixels per metre. OxyLayer uses the Rust png crate for this chunk. [ITU-T T.871, JPEG File Interchange Format](https://www.itu.int/rec/T-REC-T.871) describes the APP0 JFIF density units and fields. Original raster tests export and reopen a 300 DPI image in both formats.

## EPS import

- Adobe Systems, *Encapsulated PostScript File Format Specification*, version 3.0, Technical Note 5002. The reader uses the DOS binary header and TIFF section offsets, EPSI hexadecimal preview rows and the bounding box comments.
- Adobe Systems, *TIFF Revision 6.0*, sections 5 and 8. Indexed TIFF previews use the palette and strip tags. Original two-pixel test data exercises palette lookup and an interleaved alpha sample.
- Adobe Systems, *PostScript Language Reference*, third edition, chapters 3, 4 and 8. The reader maps a limited set of literal numeric path and graphics operations to tiny-skia. Original fixtures check the origin and Y direction, saved paths, arcs and rejection of unsupported operators.

- The same reference describes ASCII85 and run-length filters, planar image samples, clipping and axial shading. The print-page reader recognizes a narrow sequence of literal drawing data observed in an authorized EPS sample. It does not execute the prolog or read the private editing stream. Synthetic tests exercise planar RGB, clipped alpha, gradient reuse, incomplete data and fallback.

The [Tide fixture](../crates/oxylayer-io/tests/fixtures/Tide.eps) is an original illustration made from numeric drawing commands for these tests. The path screenshot shows its foreground wave after a control handle edit in OxyLayer. The grouping and layer search screenshots use the same fixture with three groups created in the editor.

## Compositing

The [W3C Compositing and Blending Level 1 specification](https://www.w3.org/TR/compositing-1/) describes source-over, source-atop and blending with a partially transparent backdrop. Original tests exercise fractional alpha, overlap, group isolation and clipping. The compositing screenshot uses the Tide fixture with the wave paths grouped, resized, pixelated and clipped to the sun in OxyLayer.

The recovery and export screenshots use the original mountain illustration and editable typography described above. No third-party EPS artwork is distributed.

## Vector tools and SVG

The [SVG 2 specification](https://www.w3.org/TR/SVG2/) describes path commands, coordinate systems, painting, gradients and group opacity. [usvg 0.45.1](https://docs.rs/usvg/0.45.1/) normalizes supported SVG shapes and transforms. Its text and system font features are disabled. Both image resolvers are disabled. The writer emits paths, transforms, paint and opacity directly from OxyLayer drawings.

[Kurbo 0.13](https://docs.rs/kurbo/0.13.1/) represents curves and writes SVG path data. [linesweeper 0.5](https://docs.rs/linesweeper/0.5.0/) computes intersections and contours with each input's fill rule. The Pen tool and segment splitting use cubic Bézier control points and de Casteljau subdivision. These libraries are available under MIT or Apache-2.0.

[Orchard.svg](../crates/oxylayer-io/tests/fixtures/Orchard.svg) is an original illustration made for OxyLayer. The screenshot shows a second leaf drawn in the editor. Tests cover the SVG and project round trip, group opacity, compound contours, selection export and unsupported input.

## System fonts and path text

[fontdb 0.24](https://docs.rs/fontdb/0.24.0/fontdb/) discovers installed faces using the filesystem and the Rust [fontconfig-parser](https://docs.rs/fontconfig-parser/) on supported systems. The project stores OpenType [PostScript names](https://learn.microsoft.com/en-us/typography/opentype/spec/name) (name ID 6). HarfRust applies the [kern feature](https://learn.microsoft.com/en-us/typography/opentype/spec/features_ko#tag-kern) and provides cluster indices and advances. The editor maps those clusters to character selections and positions outlines along a flattened Kurbo contour.

The curved title screenshot uses the original Orchard illustration with a copy of its sky circle as the baseline and the bundled Ubuntu Light face. No system font files are included.

## Fills and layer styles

The [SVG 2 paint servers specification](https://www.w3.org/TR/SVG2/pservers.html) defines gradient units, transforms, stop offsets and spread methods. The SVG reader uses the resolved gradient geometry from usvg. The editor expresses the handles relative to the local outline and uses the same geometry for tiny-skia rendering and SVG export.

The [Solstice illustration](../crates/oxylayer-io/tests/fixtures/Solstice.svg) is original SVG artwork for this project. It exercises multicolor linear and radial gradients, partially transparent stops, silhouettes and group placement. The screenshot shows a radial gradient added to the sun with the editor's canvas handles. Pattern tiles, angular paint, lighting and the four palette presets are generated locally in Rust.

## Smart selections

The [Toucan image](../crates/oxylayer-io/tests/fixtures/Toucan.png) is original vector artwork drawn for this project and rasterized with OxyLayer. The two screenshots show that image in the desktop editor before and after automatic masking. The test reads the same PNG and verifies source pixels, mask coverage, project persistence and transparent PNG export.

The Rust selection code compares premultiplied color and alpha, uses an iterative four-neighbor flood for connected regions, samples the image perimeter for automatic background detection and applies sliding minimum or maximum filters to move selection edges. It uses no external service, model weights or third-party image assets.

## Retouch

The screenshot shows a highlight added to the wing of the original [Toucan image](../crates/oxylayer-io/tests/fixtures/Toucan.png) with the Healing Brush on a separate layer. The brush tests generate colors, marks and edges in Rust.

The Rust brush engine reads a fixed snapshot during a stroke. Healing estimates a per-channel median color shift from paired samples around the brush perimeter. Spot Repair compares nearby patches by squared color difference along that perimeter and penalizes missing samples. All processing stays local.

## Adjustment layers

Adjustment layers reuse the Rust color and filter stack. The compositor filters a copy of the underlying image and blends the adjusted color through the layer mask while preserving the original alpha. Tests use small synthetic buffers and generated selections.

## Workspace

The tool strip uses original icons drawn in Rust with egui lines, curves and simple geometric shapes. The editor draws them at the current display scale without loading an external icon set.

## Freehand brush strokes

The public behavior reports in [PhotoCraft issue 2138](https://github.com/storytold/photocraft/issues/2138) and [PR 23767](https://github.com/storytold/photocraft/pull/23767) motivated separate controls for curve interpolation, stabilization and catch-up. OxyLayer uses original Rust code with cubic Hermite interpolation, unit tangent bisectors and its own stabilization response. The implementation uses no external brush code, calibration tables, artwork or input recordings. Tests generate circles, waves, spirals, zigzags and simulated pressure locally.

## Brush tips and presets

The included brushes are original parameter combinations. Previews run a generated sine wave with simulated pressure through the same Rust path and coverage code used for painting. The cursor and stamp share the ellipse axes. A per-gesture coverage map stores strength only in touched tiles, with blending against the original layer or mask.

## Textured brushes

Charcoal and Spatter use generated grain and per-mark variation. Blossom uses a five-lobed polar curve with a cutout center, generated in Rust. Imported tips use alpha or inverse luminance with the existing Rust image decoder. Saved presets keep only a bounded grayscale mask and brush settings. Tests generate their own masks and raster fixtures.

## Brush collections and packs

OxyLayer defines its own versioned JSON brush pack format (`.oxybrush`). Version 1 stores a collection name and named OxyLayer brush profiles, including grayscale tips and stroke options. Profiles use a neutral color and tool. The library generates previews locally and stores favorites and membership separately from artwork. Tests generate profiles and masks in Rust.

## Palettes and sampling

Studio is a set of original sRGB swatches. The magnifier reads OxyLayer's rendered canvas or the selected raster through its inverse layer transform. Neighborhood samples weight each sRGB channel by pixel alpha. Tests generate their own pixels, transforms and input events.
