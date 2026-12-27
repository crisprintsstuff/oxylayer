# Changelog

## Unreleased

## 0.5.0

- Install OxyLayer in OxyPortal from a `.portalapp` on Windows x64, Linux x86-64 or macOS (Intel and Apple Silicon). Stable releases and prereleases build the worker and standalone app from the same editor and include checksums for both. The worker supports OxyPortal 0.0.1-alpha.1 or later.
- Open projects and images larger than 2048 px when OxyLayer starts with a file, and recover unsaved work on canvases that size. Startup now uses the real limit of the graphics device.

## 0.4.1

- Fix the unsaved changes prompt on Windows. **Yes** saves, **No** discards, and either one lets the window or tab close. The prompt stays in front of the editor.

## 0.4.0

### Image and canvas size

- Resize the full layered image in pixels or percent. Lock proportions, choose bilinear or nearest-neighbor sampling and set print resolution. PNG and JPEG exports carry the document DPI.
- Change canvas bounds with a nine-point anchor and preview. Keep pixels outside the canvas and undo a resize in one step.

### Rulers, grid and guides

- Drag guides from pixel rulers or enter exact positions in **View → Grid and Guides…**. Guides follow the artwork through resizing and cropping, support Undo and save with each project.
- Set grid spacing and subdivisions. Snap moving layers to visible grid lines and guides in Arrange, or hold Alt/Option to move freely.

### Arrange

- Show temporary alignment lines and pixel distances while moving layers in Arrange. Snap to equal gaps between neighbors or repeat the spacing at either end of a row or column.
- Unlock width and height in Arrange to stretch layers and groups independently along each axis. Set a pivot, skew the artwork and save reusable transform presets locally.
- Align layers and groups to their selection, the canvas or a fixed key layer. Distribute centers, equalize gaps or enter an exact horizontal or vertical gap in pixels.

## 0.3.0

### Canvas navigation

- Hold R and drag to rotate the view while keeping your tool active. Shift snaps to 15° increments. Each tab keeps its own angle without affecting saved artwork or exports.
- Zoom around the pointer with the wheel, pan with Space and a drag or scroll, and use the status bar to fit the rotated canvas, zoom to 100% or set an exact angle.

### Painting

- Shift-click to connect brush or eraser strokes with a straight line. Mirror marks across either or both canvas axes, including on layer masks.
- Choose an image brush blend mode and adjust pen pressure with a response curve. Both settings travel with saved presets and brush packs.
- Lock transparency on raster layers to recolor soft edges without changing opacity. Brush, Fill, Gradient and retouch tools respect the lock.
- Capture movement and release positions between frames. Round fast Brush and Eraser curves by default, with an option to keep straight segments.
- Add adjustable stabilization, separate pause and release controls, and opt-in pressure for size, opacity and flow on devices that report force. Remember these preferences locally.

### Brush library

- Search brush previews, star favorites and organize presets into local collections. Share filtered sets as self-contained `.oxybrush` packs without replacing existing brushes.
- Add Charcoal, Spatter and Blossom brushes. Import image tips or make one from a raster layer, then save it in a local preset.
- Adjust layer grain, scatter, size variation and rotation on Brush and Eraser. Use pen pressure for grain and scatter and set a minimum brush size.
- Choose from nine brush presets with stroke previews. Save, update, rename and delete custom brushes locally. Adjust tip roundness, angle and spacing for Brush and Eraser.
- Limit opacity per stroke on images and masks. Use Flow to control how quickly overlapping marks build toward the limit. Start a new stroke to build more color or erase further.

### Colors and palettes

- Save named color palettes, reuse recent colors, edit hex values and swap foreground and background with X. Apply swatches to Brush, Pen, text, shapes and gradient stops.
- Magnify and sample the canvas or a transformed raster layer. Average up to 11×11 pixels, Shift-click for the background color or Alt/Option-click while brushing.

### Fills and gradients

- Add editable solid, gradient and pattern layers from **Layers → + Fill**. Drag gradient handles and stops on the canvas. Start from a selection to create a layer mask.
- Repeat an imported image or selected artwork as a pattern with adjustable scale, angle and placement. Projects embed the tile. Older builds cannot open projects containing fill layers.
- Fill connected regions, all matching pixels or an entire selection with **Fill (F)**. Adjust tolerance and opacity on images and masks.
- Drag out linear, radial or angular gradients with **Gradient (G)**. Preview the result, reverse the colors, fade to transparency or blend a layer mask. Hold Shift to snap and press Escape to cancel.

### Selections and clipboard

- Paint selections with **Quick Mask (Q)** or **Selection Brush**. Add and subtract with a soft or hard brush, check coverage in black and white, and undo strokes independently of artwork.
- Load a layer or group’s transparency as a selection. Smooth small gaps and specks or select an inner border before feathering.
- Use the Edit menu to cut, copy, copy merged artwork and paste in place. Move selected pixels to a new layer by dragging with Arrange, or use Ctrl/Command+J to copy them at their original resolution.
- Keep clipping masks attached to their base when inserting an unclipped layer into a clipping stack.

### Layer masks

- Adjust mask density and feather without changing painted coverage. Move a mask independently, unlink it from the artwork or copy it to another layer. Apply a mask to image transparency with Undo support.
- Shift-click a mask thumbnail to disable or enable it. Alt/Option-click to inspect and paint the mask in grayscale. Right-click for mask settings.

## 0.2.0

- Resize Layers and Inspector, remember panel widths and reset the workspace from View. See where layers will land while dragging them into groups or between rows.
- Choose tools from a redesigned strip of vector icons, follow hints in the status bar and open the keyboard shortcut guide with F1.
- Start a new canvas with Square, Portrait, HD or 4K dimensions and swap width and height.

- Opt into wgpu Arrange previews for simple image stacks from the View menu. Reuse uploaded textures while transforming layers and release them after the gesture.
- Cache the unchanged backdrop during CPU previews. Keep clipping stacks and groups together, and render at full resolution for final display and export.

- Add editable adjustment layers above artwork or inside a group. Apply color changes, Levels, Curves and filters, change their blend and opacity, or clip them to the stack below.
- Turn a selection into an adjustment mask on creation. Paint and invert masks, compare changes, and save adjustments in OXY1 projects. Older builds cannot open projects containing the new layer type.
- Start Brush and Eraser strokes at the initial press so fast drags cover the first segment on images and masks.

- Retouch image layers with Spot Repair (J), Healing Brush (H) and Clone Stamp (S). Pick a source on the canvas and keep its offset across strokes with Aligned.
- Sample visible layers onto a blank layer to keep source pixels intact. Retouch respects selections, layer transforms and locks. Undo each stroke in one step.

- Select connected or matching canvas colors with the Wand (W). Combine picks and outlines, expand or contract edges and inspect protected areas with a red overlay.
- Select a subject or hide a uniform background with an editable image mask. Optionally remove enclosed matching colors. Preserve source pixels and existing mask protection.

- Edit linear, radial and angular gradients on text and shapes. Drag endpoints and stops on the canvas, adjust stop opacity and choose presets or repeating patterns.
- Position strokes inside, outside or centered. Add inner shadows and outer glows. Copy, paste and clear styles without flattening the layer.
- Preserve supported linear and centered radial gradients in SVG, including stop positions, opacity and spread. Keep older two-color OXY1 gradients editable.

- Search installed fonts, preview text and save favorites. Preserve font requests in OXY1 projects and warn when a bundled substitute is needed.
- Select and edit text on the canvas. Resize auto-height text boxes and adjust kerning, baseline shift and paragraph spacing. Scroll the font list and inspector without zooming the canvas.
- Place live type on a copy of a shape’s first contour, adjust the baseline with the node tools and convert lettering to editable outlines.

- Draw open strokes and closed Bézier shapes with Pen. Convert preset shapes to paths, split segments, switch between lines and curves and delete anchors.
- Combine two selected shapes with Union, Subtract, Intersect or Exclude in Arrange. Keep an editable result and restore the inputs with Undo.
- Open supported SVG artwork as editable paths and groups. Place SVG as an image layer. Export visible artwork or selected layers to SVG with text converted to outlines.

- Apply opacity, blend modes, color adjustments and ordered effects to nested groups. Create group masks from selections or paint them, then transform them with their members.
- Clip images, text, shapes or groups to the layer below. Keep the base silhouette across multiple clipped layers, including soft mask edges. Save these settings in editable OXY1 projects and render them in exports.
- Correct blending over partially transparent pixels. Non-Normal modes in existing projects may look different along translucent edges.

- Select multiple layers, search by name or type, and organize layers in nested groups. Move members between groups and duplicate, reorder or delete a selection in one undo step.
- Arrange groups and selections with a shared frame for movement, proportional scaling, rotation, flips and alignment. Keep individual layer contents editable.
- Save groups in OXY1 projects. Group visibility applies to the canvas and exports, and group locks protect their members. Older builds can ignore those group settings.

- Work in multiple document tabs with independent selections, views and history. Jump between named undo and redo entries.
- Save local recovery copies of changed projects every 30 seconds. Reopen recovered work in separate unsaved tabs after an interruption.
- Export PNG, JPEG and lossless WebP with scale, transparency, background and JPEG quality controls.
- Open simple EPS drawings and supported RGB Illustrator print pages as separate paths and images. Fall back to TIFF or EPSI previews when available. Place and Replace still import one raster layer.
- Edit Bézier anchors, control handles and compound fills in Shape. Save editable paths in OXY1 projects. Older builds cannot read the new path shape.
- Limit compositing to transformed layer bounds, scroll Layers to the selection and draw visible rows on demand. Reduce temporary memory when reopening large raster layers.

- Add multiline text layers with Ubuntu Light and Hack Regular, alignment, tracking, line height and size controls. Group typing into a single document undo step.
- Draw rectangles, rounded rectangles, ellipses and stars. Edit fills, two-color linear gradients, strokes and drop shadows on text and shapes.
- Arrange, duplicate, apply effects and save editable design layers. Rebuild outlines at the placed scale for previews and flattened PNG export.

- Adjust exposure, tone and color on one image layer or the whole canvas. Compare edits against the original and preview changes in layer thumbnails.
- Edit Levels and RGB or individual channel Curves over a histogram. Stack, reorder, mix and bypass these controls alongside Gaussian blur, Sharpen, Pixelate and Vignette.
- Save layer and canvas effects in editable OXY1 projects. Preserve existing canvas vignette rendering and allow continuous intensity changes. Keep transparent edges free of hidden colors when blurring and pixelating.

- Select rectangles, ellipses or freehand areas, feather and invert the selection, and constrain brush, eraser and clear operations to it.
- Create editable raster layer masks from selections or paint on a white mask. Masks follow transformed layers and persist in OXY1 projects.
- Preview and apply a crop with a thirds grid, corner handles, aspect ratios or selection bounds. Keep off-canvas pixels and undo canvas size changes.
- Preserve redo when painting in a protected area and recognize keyboard modifiers even when keys are released before the next frame.

- Add Arrange with on-canvas selection, proportional resize, rotation, snapping, nudging, numeric transforms, alignment and flips.
- Place, drop or paste an image as a new layer, replace an existing image in place, or create a canvas with custom dimensions and background.
- Add layer previews, inline rename, drag reordering, lock, duplicate, delete, blend modes and opacity.
- Show controls for the active tool in the Inspector. Add brush color, hardness, flow, cursor preview, eyedropper and keyboard shortcuts. Map brush input into transformed layers.
- Include effects in undo and redo. Share unchanged raster data across history snapshots and render a smaller preview while arranging large canvases.
- Correct flipped image edges and interpolation around transparent pixels. Existing OXY1 projects remain editable.

## 0.1.1

- Add a per-user Windows setup executable with Start menu and optional desktop shortcuts.
- Launch the Windows release executable without opening a console window.
- Add a Linux Flatpak bundle and verify the installed build in the release workflow.

## 0.1.0

- Add desktop New, Open, Save, Save As, and Export PNG commands with keyboard
  shortcuts and prompts before discarding unsaved work.
- Preserve effect settings alongside editable layers in `.oxy` projects.
  Export uses the same composited pixels as the canvas.
- Add suite contribution and release guides, cross-platform CI, and
  checksum-verified release packaging.
- Give the Layers and Effects panels independent scroll state and remove the
  duplicate-ID warnings from debug builds.
- Match the suite File menu styling on Windows and Linux and use the native
  macOS menu bar with Command shortcuts.
- Make layer selection, renaming, visibility, and stacking order editable.
  Show usable tools in the rail and expose brush and eraser size and opacity.
- Add canvas fit, 100% zoom, and panel toggles to the View menu.
- Remember recent projects locally. Show unsaved changes in the editor and
  offer Save, Discard, or Cancel before replacing or closing an edited project.
