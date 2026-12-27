# OxyLayer

OxyLayer is an open-source, layered image editor for Windows, macOS, and Linux, written in Rust. Place photos, arrange layers directly on the canvas, paint, and save your work as an editable `.oxy` project or export a flattened PNG, JPEG or WebP.

![OxyLayer arranging a mountain illustration under the Viewfinder frame](docs/images/editor.jpg)

OxyLayer 0.4.1 fixes a Windows prompt that kept the app from closing with unsaved changes. OxyLayer 0.4 adds image and canvas resizing, rulers and guides, smart alignment, independent stretching and skew, and tools to align and distribute layers. Use **Save As** to keep a copy of older projects. OxyLayer 0.3.0 can open projects saved in 0.4 but may ignore nearest-neighbor sampling and skew, and can discard guides when saving.

- Release notes for [0.4.1](docs/releases/v0.4.1.md) and [0.4.0](docs/releases/v0.4.0.md), plus the [changelog](CHANGELOG.md)
- [Contributor guide](CONTRIBUTING.md), [agent instructions](AGENTS.md), and [clean-room guidelines](docs/CLEAN_ROOM.md)

## Download

Get OxyLayer from [GitHub Releases](https://github.com/crisprintsstuff/oxylayer/releases/latest). The 0.4.1 release includes these packages and `SHA256SUMS.txt`.

| Platform | Packages |
| --- | --- |
| Windows 10/11 x64 | Run Setup or extract the portable ZIP and open `OxyLayer.exe`. |
| macOS 11 or later, Apple Silicon and Intel | Open the universal DMG and drag OxyLayer to Applications. The app is ad-hoc signed. |
| Linux x86-64 | Extract the portable tarball and run `oxylayer`, or install the Flatpak bundle. |

```sh
flatpak install --user ./OxyLayer-0.4.1-linux-x86_64.flatpak
flatpak run io.github.crisprintsstuff.OxyLayer
```

OxyStudio builds with OxyLayer in **Apps** can install and update it from the official releases. On Windows that uses Setup. On macOS and Linux it uses the DMG and portable tarball, respectively. [OxyStudio](https://github.com/crisprintsstuff/OxyStudio)

### OxyPortal packages (development build)

Upcoming releases also include an optional `.portalapp` for Windows x64, Linux x86-64 and universal macOS. Standalone OxyLayer works without OxyPortal. Both use the same editor and open the same `.oxy` projects. Preferences and recovery copies are separate.

Download the [package for your platform](docs/portalapp.md) and verify it against the release's `SHA256SUMS.txt`. Open it in [OxyPortal](https://github.com/crisprintsstuff/OxyPortal) 0.1.0-beta.1 or later. Check the version and source before choosing **Trust and install**. Workers run with your user permissions. Use local installation until OxyPortal supports discovery from OxyLayer releases.

## Quick start

1. In the Viewfinder sample, choose **Replace…** to put your own image in the selected placeholder. The frame and ring stay above it. To start from scratch, use **File → New** and choose Square, Portrait, HD, 4K or custom dimensions. Swap width and height to change orientation. Use **File → Open** for an existing image or project.
2. Choose **File → Place Image…**, drop a file, or paste a clipboard image to add it above the selected layer. OxyLayer supports PNG, JPEG, WebP, TIFF and BMP files, plus the SVG and EPS formats described below.
3. Use **Arrange** to drag the artwork, resize with any square handle or rotate with the round handle. The inspector offers precise position, size, rotation, flips and alignment. The original pixels stay intact as you arrange.
4. Add a layer with **+** in Layers, switch to **Brush** and choose a color, or sample from the rendered canvas with **Eyedropper**. Brush size is measured in layer pixels.
5. **Save As** preserves layers and effects in an `.oxy` project. **Export…** renders the canvas without selection handles or writes supported artwork as SVG.

## Interactive previews

**View → GPU Arrange previews** opts into drawing image layers as textured quads through the existing wgpu renderer while you drag, rotate or resize. The editor remembers the setting. It supports Normal blending and opacity on simple raster stacks with up to 64 MiB of source pixels. Groups, clipping, masks, artwork, active effects and oversized textures use the CPU compositor. A software graphics adapter can run the same preview path without hardware acceleration.

CPU previews reuse the unchanged layers below the edit and limit the long edge to 640 pixels. Live previews can differ slightly in sampling or color rounding. Releasing the pointer restores the full-resolution CPU rendering. Saving and exporting never use the preview.

## Documents, recovery and export

**New** and **Open** each add a tab. Opening the same project again brings its tab forward. Drop an `.oxy` file to open a project or drop an image to place it in the active document. Each tab keeps its own view, selection and undo history. Choose **History** to jump between up to 50 edits. Editing from an earlier step replaces the redo entries.

| Recover a project | Export a copy |
| --- | --- |
| ![A recovered version of the Alpine project in a separate tab](docs/images/recovery.png) | ![JPEG export with scale, quality and background controls](docs/images/export.png) |

A dot marks unsaved changes. Every 30 seconds, OxyLayer checks open tabs and writes changed projects to the local app data folder under `recovery`. After an interruption, the last completed copies reopen as **Recovered** tabs. Use **Save As** to keep one. The original files stay untouched. Recovery preserves project contents only. Temporary selections, undo history and edits made since the last copy are lost after a crash. Saving or discarding a project removes its recovery copy.

Use **Export…** to choose PNG, JPEG or lossless WebP and preview the output dimensions. Scale resamples the rendered canvas from 1% to 400%, up to 100 megapixels and 32,768 pixels per side. PNG and WebP can keep transparency or use a solid background. JPEG always uses a background and offers a quality slider.

## Image and canvas size

Open **Image → Image Size…** to resize the whole composition, including hidden and locked layers. Enter pixels or a percentage of the original dimensions. **Lock aspect ratio** keeps the proportions of the original canvas. Turn it off to stretch the artwork. Resizing changes layer placement and scale while preserving source pixels, editable type, paths, fill layers and masks.

- **Resolution** shows the print size in inches. Changing DPI alone keeps the same pixel dimensions. OxyLayer saves DPI in the project and writes it to PNG and JPEG exports. It reads equal horizontal and vertical densities from PNG and JFIF headers. Files without a supported density open at 72 DPI.
- **Raster sampling** controls how transformed image layers render in the document. Use **Bilinear** for smooth edges or **Nearest neighbor** for crisp pixel art. The latter uses CPU Arrange previews. Export at 100% to avoid a second scaling step.

Open **Image → Canvas Size…** to change the bounds around the artwork. Pick one of nine anchors and check the pink frame in the preview. For example, anchor the middle left and increase the width to add space on the right. Shrinking the canvas keeps off-canvas pixels. To paint across a larger canvas, add a new image layer with **+**.

Both dialogs support **Reset**, **Cancel** and **Apply**. Each applied change takes one undo step. Changing pixel dimensions clears the temporary selection and fits the result to the workspace. The limit is 100 megapixels and 32,768 pixels per side, or the device texture limit if lower.

Use **Save As** to keep a separate copy for older versions. They may ignore nearest-neighbor sampling or the skew that preserves a rotated layer during an uneven stretch.

## Draw and edit paths

Try the [Orchard SVG](crates/oxylayer-io/tests/fixtures/Orchard.svg). Choose **File → Open**, sample the green leaf with **Eyedropper** (I) and press **P** to draw another leaf. Click at the stem, drag to make a curved edge, click for the tip, drag back along the opposite edge, then click the first anchor to close it.

![A new leaf drawn with Pen and selected for node editing in Shape](docs/images/vector-tools.png)

- **Pen** uses the current brush color. Click for a corner or drag to set the direction and length of the curve handles. Finish with Enter for an open 3 px stroke, or close a path with at least three anchors for a fill. Backspace takes back the last point. Esc cancels. A draft stays in its tab until you finish or switch tools. Finish it before saving or exporting.
- **Shape** (U) edits the finished path. Drag a square anchor to move it with its cubic handles or drag a round handle to change the curve. Select an anchor and choose **Split** to insert a midpoint on the next segment without changing its shape. **Line / Curve** straightens the segment or adds curve handles. **Delete node** removes the selected anchor. **Convert to path** turns a preset shape into editable points.
- **Arrange** (V) offers **Combine shapes** when you select two shape layers. Use visible, unlocked, closed shapes at the same level without clipping or masks. **Union** keeps both areas, **Subtract** cuts the upper shape out of the lower one, **Intersect** keeps only the overlap, and **Exclude** removes the overlap. The result is one editable path at the lower layer’s position in the stack, with its style. Undo restores both layers. Operations use outlines before stroke and effects, with up to 4,096 commands per input.

## Import and export SVG

**Open** reads supported SVG artwork as paths and groups. **Place Image…**, **Replace…** and dropping SVG onto the canvas render one image layer. Save an `.oxy` project to keep the full editor state.

- The reader supports paths, rectangles, circles, ellipses, lines, polygons and polylines with transforms, opacity, solid colors, simple strokes and gradients. Linear and centered radial fills support up to 16 stops including endpoints, with stop opacity, positioning and spread. Stroke caps and joins can look different. Some groups may be simplified.
- Convert text to outlines first. Linked content, images, scripts, masks, clipping, filters, dashed strokes, patterns, skewed radial fills and radial fills with a separate focal point are unsupported. OxyLayer reads UTF-8 SVG locally with external image loading disabled. Limits include 8 MiB per file, 4,096 layers, 131,072 path commands, 16,384 pixels per side and 33,554,432 canvas pixels.
- Choose **Export… → SVG** for visible artwork. **Selected layers only** preserves placement on the original canvas and omits unrelated layers, canvas effects and the canvas background. Text becomes outlines. Export generates new SVG IDs. Transparent layers and solid canvas backgrounds are supported. For photos, shadows, glow, angular gradients, patterns, inside or outside strokes, effects, masks, clipping or non-Normal blending, use a flattened image export.

## Import and edit EPS artwork

Choose **File → Open** for an `.eps` or `.epsi` file. The status bar reports how many layers OxyLayer recovered or which raster preview it used. **Place Image…**, **Replace…** and dropping an EPS into an existing canvas create one raster layer.

![Editing a wave with Bézier handles in the Shape tool](docs/images/paths.png)

Try the [Tide EPS example](crates/oxylayer-io/tests/fixtures/Tide.eps). Double-click a wave with **Arrange**, or select a path in Layers and choose **Edit…**. Drag a square anchor to move it or a round handle to change the curve. Use **Even-odd fill** to control holes in compound paths. Change the fill, gradient, stroke or shadow in the inspector. Press **V** to move, rotate or scale the whole path.

**Save As** keeps editable paths and embedded images in the `.oxy` project. You can reopen it without the source EPS. Older builds cannot open projects containing the new path shape. Export produces a flattened image.

### EPS compatibility

- Simple numeric EPS drawings can contain lines, curves, arcs, rectangles, RGB or grayscale fills, strokes and basic transforms. One PostScript point maps to one canvas pixel. Strokes become filled outlines.
- Some Illustrator EPS files contain a readable RGB print page. OxyLayer can recover separate filled paths, axial gradients and clipped RGB images from a subset of those pages. Paint order determines layer order. Outlined letters remain shapes. Original text, groups and layer names are unavailable. Gradients use two stops across the path bounds, so their appearance can change. Image clipping becomes transparency.
- The Rust reader never executes PostScript or loads external resources. When it cannot recover a complete drawing it tries an embedded TIFF or grayscale EPSI preview, or a supported raster rendering. A preview retains its original resolution and dithering. Unsupported files without a usable fallback report an error.
- EPS input is limited to 128 MiB. The simple path and Illustrator print readers accept PostScript sections up to 2 MiB and 32 MiB respectively. Layered import allows up to 4,096 objects with additional limits on path complexity and total pixels. The canvas must fit within 16,384 pixels per side, 33,554,432 pixels total and the display texture limit.

## Organize layers

Open [Tide.eps](crates/oxylayer-io/tests/fixtures/Tide.eps), select **Path 6** in Layers and Shift-click **Path 5**. Choose **Group** and press F2 to name the two birds. Use **Arrange** to drag, resize or rotate them together. Expand the group to edit a bird separately.

| Transform the Gulls group | Select groups by searching |
| --- | --- |
| ![Two birds sharing one transform frame with the Ocean group collapsed](docs/images/groups.png) | ![A search for group with all three results selected](docs/images/layer-search.png) |

- **Select multiple layers** with Ctrl-click (Command-click on macOS). Shift-click a row for a range at the same level. In Arrange, Shift-click artwork to toggle the outermost group or an ungrouped layer. Double-click to reach the object inside. Drag a selected member to move the selection.
- **Search** by name or type, including `group`, `image`, `fill`, `gradient`, `pattern`, `text`, `shape` and `path`. Matches include members of collapsed groups. **Select results** is available when all matches share a parent. Search and disclosure settings stay with the tab.
- **Group** collects selected siblings at the position of the topmost selection, preserving their relative order. Grouping nonadjacent layers can change which artwork overlaps. **Ungroup** keeps the current placement. Groups can nest up to 32 levels.
- **Reorganize** by dragging a name within its level. Drop in the center of a group name to move inside. Right-click a member for **Move out of group**. Duplicating a group creates independent copies of its members. Deleting a group removes its contents in one undo step.
- **Transform** the selection with the square handles, round rotation handle, arrow keys or Arrange inspector. Shared transforms include hidden members. A locked member blocks the transform. Hiding or locking a group preserves individual visibility and lock settings.
- **Save** as `.oxy` to retain groups and editable artwork. Use a build with group support to reopen them. Older builds can ignore group visibility and locks, and editing the layer order there can break group membership.

### Align and distribute layers

Select two or more layers at the same level, press **V**, then choose **Align & distribute** in Arrange. To make a row, align the tops and choose **Horizontal** under **Equal gaps**. For a column, align the left edges and choose **Vertical**. Each button performs one undoable edit.

- **Selection** aligns each layer to the combined bounds. Automatic distribution keeps the two outer layers in place. An exact gap keeps the leftmost or topmost layer fixed.
- **Key layer** lets you choose a fixed reference from the selection. Look for its gold outline and the **Key** label in Layers. You can use a locked layer as the key. Other selected layers must be unlocked.
- **Canvas** aligns each layer to a canvas edge or center. Automatic distribution places the outer layers against the canvas edges. An exact gap centers the whole row or column on the canvas.

**Equal gaps** measures the space between facing edges. **Centers** spaces the layer centers evenly, which can produce different gaps for layers of different sizes. Both need three layers unless you use **Canvas**. If there is too little room for equal gaps, enter an **Exact gap** in pixels and choose a direction. Fractional values work, and zero places the edges together.

OxyLayer orders layers by their centers along the chosen document axis. Rotating the view keeps that order. Bounds include transparent margins, rotation and skew. A group counts as one item and moves with its hidden members and linked masks. Use the **Transform** tab to move or resize the whole selection as one frame.

## Blend, mask and clip groups

To put waves inside a sun, group the waves and place that group immediately above the sun in Layers. Select the waves and check **Clip to layer below**. Move or resize the waves with **Arrange**. The sun stays in place and defines the visible outline.

![Ocean clipped to Sun in Tide, with Pixelate applied to the six waves together](docs/images/compositing.png)

- **Clipping masks** work with images, shapes, text and groups. An arrow marks each clipped row. Consecutive clipped rows share the nearest unclipped layer below at the same level. Its mask, opacity and blend mode apply to the combined result. Hiding the base hides the stack. Reordering can change the base. If no base remains, move the clipped row above one or uncheck clipping to reveal it.
- **Group opacity and blend mode** apply once to the combined artwork. At 100% Normal, an unstyled group lets its members blend directly with lower layers. Adding a mask, active adjustments or effects, changing opacity or blend mode, or using the group in a clipping stack combines its members first.
- **Group masks** start at canvas size. Use **Mask from selection** or **Add white mask**, then click the mask thumbnail to paint. Transforming the group moves the mask with its members. Moving a single member leaves the mask in place.
- **Group effects** run on the combined artwork within the canvas, before the group mask. Choose **Group** in Color Adjustments or Effects. Individual members remain editable.
- **Save** an `.oxy` project to keep these settings. Older builds may ignore them. **Ungroup** removes the group's own mask, clipping setting, adjustments, effects and blending. Undo restores the group.

## Select, mask and crop

Choose **Select & Refine** and drag a rectangle, ellipse or freehand lasso. Press **W** for the **Wand**, then click a color on the visible canvas. **Contiguous pixels only** follows connected neighbors. Turn it off to find matching colors anywhere. Adjust **Tolerance** to retune the latest wand pick.

- Use **Replace**, **Add**, **Subtract** or **Intersect** to combine picks and outlines. Hold Shift to add, Alt (Option on Mac) to subtract, or both to intersect.
- **Smooth** removes small islands and fills pinholes. **Expand** moves the edge outward or contracts it with a negative value. **Border** keeps a band inside the edge. Try it with **Select all** to make a frame. **Feather** softens the result. **Reset edges** restores the selection before these refinements.
- The selection stays in canvas coordinates while you paint, erase or clear pixels on the current layer. Deselect to work on the whole layer again. Selections are temporary and never appear in exports.

### Paint a selection

1. Start with a selection or paint one from scratch. To follow existing artwork, choose **Load layer transparency** in Select & Refine or right-click a layer name and choose **Load transparency**. This uses the layer or group in isolation, including its mask, opacity, effects and placement. It works on locked or hidden layers.
2. Press **Q** for a red overlay or click **Selection Brush** for a dark overlay. Both mark protected pixels. Switch to **Black & white** to see selected pixels in white and partial coverage in gray.
3. Press **B** to add or **E** to subtract. **X** switches modes. Hold Alt (Option on Mac) when starting a stroke to reverse it temporarily. Use **[** and **]** to resize the brush. **Hardness** controls the edge. Overlay opacity only changes the preview.
4. Undo and Redo operate on the temporary selection while Quick Mask is open. Escape cancels an active stroke or discards the session. Press **Q** or **Enter** to apply and return to your previous tool. Switching tools also applies the selection. An edited selection becomes the starting point for further refinements. Clearing it and applying removes the selection restriction.

### Copy and move selected pixels

Use **Edit** to work with pixels on a single visible image layer. Click its image thumbnail if you were painting a mask. With no pixel selection, Copy and Cut use the full canvas area. Select a smaller area first to keep the clipboard image compact.

- **Copy** sends the selected image to the system clipboard with its own transform, opacity, effects and mask. **Cut** also removes selected pixels from the unlocked source after the clipboard accepts the image. Fully masked pixels stay on the source.
- **Copy Merged** captures the visible canvas inside the selection, including groups, clipping, text, shapes and canvas effects. Use it to copy a finished composition.
- **Paste** centers the image on a new layer. **Paste in Place** restores the original canvas coordinates of the last matching image copied in this session, even across tabs. Images from other apps use the usual centered placement and shrink to fit if needed.
- **Layer via Copy** creates a layer at the original position without using the clipboard. It keeps source resolution, transforms and editable layer effects. With no pixel selection, the same shortcut duplicates the selected layers.
- To move a cutout, choose **Move pixels** or press **V** for Arrange, then drag inside the selection. **Esc** cancels. Release to put the moved pixels on a new layer. Undo restores the source and removes the new layer in one step.

### Remove a background

Open the [Toucan image](crates/oxylayer-io/tests/fixtures/Toucan.png) and press **W**. Set tolerance to 7%, check **Include enclosed background**, and click **Select subject**. Try **Expand** at −1 px and **Feather** at 1 px. The gaps between the feet and perch should be shaded.

| Preview with the red overlay | Background hidden by a layer mask |
| --- | --- |
| ![Toucan selection with protected areas shown in red](docs/images/smart-selection.png) | ![Toucan on transparency with an editable mask](docs/images/background-removal.png) |

- **Select subject** samples the original image layer and projects the result onto the canvas. Click again after adjusting tolerance or enclosed areas. For manual corrections, combine the selection with wand picks or a lasso, then use **Mask from selection**. Replacing an existing mask is a separate, labeled action.
- **Remove background** runs automatic detection on the entire unlocked image at its original resolution, including off-canvas pixels. It uses the current tolerance and edge settings independently of your selection. It hides the background with an editable mask and preserves any areas already hidden by that mask. Undo restores the previous mask. Save as **.oxy** to retain the original pixels, or export PNG with transparency.
- Automatic detection looks for a dominant color around the image border and follows it inward. It works best on even backdrops. Enclosed areas are protected by default so matching details inside the subject survive. Detailed scenery, hair or subjects with colors close to the background can require manual masking. All processing stays local.

### Masks and cropping

| Select and feather | Apply a layer mask |
| --- | --- |
| ![An elliptical selection with a soft boundary](docs/images/selection.png) | ![The masked landscape and its editable mask thumbnail](docs/images/mask.png) |

- **Mask from selection** keeps selected pixels visible and hides the rest. **Add white mask** starts with everything visible. Click the grayscale thumbnail to edit a mask. Brush reveals, Eraser hides, and the image thumbnail returns to editing pixels. Invert or remove the mask in the inspector. By default, masks move with their layers. Save the project to keep the mask editable.
- **Crop** lets you drag out a frame, move it, resize at the corners or choose a ratio. **Crop to selection** starts a rectangular preview around the selection, including feathered pixels. Press Enter to apply or Escape to cancel. Cropping keeps off-canvas layer pixels in the editable project. Use PNG export when you only want to share visible pixels.
- Undo and redo cover pixel changes, masks and applied crops. Drawing a selection or previewing a crop leaves the project unchanged.

### Layer mask settings

Right-click a mask thumbnail and choose **Mask settings…**. These controls work on images, fill layers, groups and adjustments.

- **Shift-click** the thumbnail to disable or re-enable a mask. A red slash marks a disabled mask. **Alt/Option-click** to inspect the mask in grayscale. White reveals and black hides. Press **Esc** to return to the artwork.
- Lower **Density** to reveal more of the hidden area, or raise **Feather** to soften edges. Neither control changes the painted mask. **Reset mask settings** restores full density, sharp edges, alignment and linking.
- In the mask inspector, drag on the canvas, enter X and Y or nudge with the arrow keys. Hold Shift to nudge by 10 pixels. Turn off **Link to layer** to keep the mask fixed on the canvas while moving or transforming the artwork. A blue dot marks an unlinked mask. Relinking preserves the current position.
- **Duplicate to** copies a mask and its settings. **Move to** also removes the original. Choose an unlocked image, fill, group or adjustment without a mask. Linked masks fit the destination grid. Unlinked masks keep their canvas placement.
- **Apply mask** writes the current coverage into the image’s transparency and removes the mask. Undo restores it. This command requires an unlocked raster image with transparency unlocked, an enabled mask with nonzero density and no active layer effects.

Older projects open with their existing masks enabled and linked at full density with no added feather. Earlier builds may ignore or discard the new settings. Save a separate **.oxy** copy when working across versions.

## Editable fill layers

Choose **Layers → + Fill** to add a canvas-sized layer above the current selection. Choose **Solid color**, **Gradient**, **Pattern** or **Pattern from image…**. An active pixel selection becomes an editable mask, including soft edges. Click the fill thumbnail to edit the paint or the mask thumbnail to paint coverage. Press **V** to move, rotate or scale the layer and its mask together.

- **Solid color** starts with the foreground color. Click its color well or open **Swatches** to change it.
- **Gradient** starts with the foreground and background colors. Choose Linear, Radial or Angular. Try a preset, click the bar to add stops, then drag the handles or stops directly on the canvas. **Fit to layer** resets the placement.
- **Pattern** repeats stripes, dots or checks with adjustable colors, spacing and angle.
- **Pattern from image…** embeds a PNG, JPEG, WebP, TIFF or BMP up to 32 MiB and 4096 px per side. Change scale, angle and X/Y offsets or replace the image. The original file is no longer needed.
- **Pattern from selection** uses the selection as the tile itself. It repeats the visible artwork inside the selection bounds across the canvas. Transparent areas and feathering carry through. Tiles can be up to 4096 px per side.

Fill layers support canvases up to 100 megapixels and 32,768 px per side. Save an **.oxy** copy to keep the fill editable. Older builds cannot open projects containing fill layers. Use PNG, JPEG or WebP for a flattened copy. SVG supports plain solid fills and linear or radial gradients subject to the [SVG export limits](#import-and-export-svg).

## Fill and Gradient

Select a visible, unlocked image layer. Click its mask thumbnail to edit coverage instead. Both tools respect selections, including feathered edges, and use **Opacity** to control the strength of the edit.

- **Fill (F)** uses the foreground color. Click a pixel to fill its connected region. Raise **Tolerance** to include more colors, or turn off **Contiguous pixels only** to reach separate areas. Matching uses the selected layer before effects. On masks, choose **Reveal** or **Hide** and click to match coverage. Use **Fill selection**, **Fill whole layer** or **Fill whole mask** to skip color matching.
- **Gradient (G)** blends the foreground into the background color or into transparency. Drag to preview, hold **Shift** to snap to 45° increments, and release to apply. **Esc** cancels. On masks the gradient runs from visible to hidden. Use **Reverse** to swap the ends.
- **Linear** follows the drag. **Radial** starts at the center and uses the drag length as its radius. For either, **Extend** holds the end colors, **Repeat** starts over and **Mirror** alternates direction. **Angular** sweeps once around the start point, beginning along the drag direction.

Each change takes one undo step. Gradients are applied to pixels at full resolution on release. For a separate editable layer, use [Layers → + Fill](#editable-fill-layers). To keep editable stops and handles on text or shapes, use the [layer fill controls](#fills-and-layer-styles).

## Colors and palettes

Open **Brush** (B), **Pen** (P) or **Eyedropper** (I). Click the left color to change the foreground, or enter a hex value such as `#086153` or `#abc` and press Enter. The right color is a second paint color. **X** swaps the two and **D** resets them to black and white. Neither changes the canvas background.

- **Swatches** shows or hides the palette. Choose **••• → New palette**, give it a name and click **+ Add** to save the current color. Each palette holds up to 60 unique sRGB colors. Right-click a swatch to copy its hex value or remove it. The menu also lets you rename or delete a palette and clear the ten most recent colors.
- The editor remembers palettes, recent colors and the two paint colors locally across documents and launches. A swatch changes RGB and keeps the target's opacity. In Text and Shape, expand **Swatches** under Fill to apply a color to the fill or selected gradient stop.
- With **Eyedropper**, hover to magnify the pixels. Click or drag and release to sample and return to Brush. Hold **Shift** to set the background color. While brushing on an image, **Alt/Option-click** samples without leaving Brush.
- **Canvas** samples the rendered image including effects. **Image layer** samples the selected raster at the corresponding position before masks, opacity and effects. Choose a single pixel or average a 3×3, 5×5 or 11×11 area in the source. Transparent pixels contribute no color. An entirely transparent sample keeps the previous color.

## Brush library

Choose **Brush** (B) or **Eraser** (E) and open the preset list above the stroke preview. Try **Round**, **Fine ink**, **Soft airbrush**, **Chisel**, **Highlighter**, **Dotted**, **Charcoal**, **Spatter** or **Blossom**. The preview shows a scaled stroke with simulated pen pressure. Picking a brush keeps your current color and tool.

- **Roundness** narrows the tip into an ellipse. **Angle** rotates it within the layer. **Spacing** sets the distance between marks as a percentage of brush diameter. Try 5% for a continuous chisel line or 160% for dots.
- **Opacity** limits the strength of a single stroke. Drag Highlighter back over itself without releasing to keep an even tint. Lift and paint again to deepen it. Lower **Flow** to build toward that limit gradually as marks overlap.
- **Save…** stores a named brush on this computer, including brush blending, smoothing, pressure response and tip controls. An asterisk marks changes. Use **••• → Reset to preset** to discard tweaks or **Update preset** to keep them in a custom brush. You can rename and delete custom brushes. Built-ins stay available.
- Presets work on images and masks. The editor remembers the current settings locally. Preset changes leave document history and saved projects untouched.

### Painting controls

- **Straight lines** — Click or paint with Brush or Eraser. Hold **Shift** to preview a line from the previous stroke endpoint, then click to draw it. Keep Shift held and click again to connect more segments. Each click is one undo step.
- **Symmetry** — Mirror marks across the vertical axis, horizontal axis or both. The guides cross at the canvas center and stay out of exports. Reflections follow the brush tip, grain and scatter. Each copy respects the selection and shares the gesture’s opacity and Undo step. Symmetry works on masks too and stays active across brush changes until you turn it off or quit.
- **Brush blending** — Use the **Normal** menu below the stroke preview to choose Multiply, Screen, Overlay or another blend mode for image pixels. The brush blends against the image as it looked at the start of the stroke. The layer’s own blend mode stays unchanged. Eraser and mask strokes always work on coverage.
- **Lock transparency** — In Layers, select a raster image and enable **Lock transparency**. Brush, Fill, Gradient and retouch tools recolor existing pixels while preserving their exact opacity. Transparent pixels stay empty. Unlock to erase image pixels, clear, cut or move selected pixels, or apply a mask. You can still paint and erase the mask. The lock is saved in the project. Earlier versions may ignore it.

### Collections and brush packs

Open **Library…** at the top of the Brush or Eraser inspector. Search within a list, click a star to toggle **Favorites**, or click a stroke preview to use that preset. The smaller preset menu stays available for quick changes.

1. Choose **+ New collection**, name it and press Enter. Click strokes to include them and choose **Finish editing**. Use **Edit brushes** to change membership later. A brush can appear in several collections. Removing a collection keeps its brushes.
2. To share presets, open a collection or filter the list. **Export pack** writes all matching presets to a local `.oxybrush` file, including embedded tips and pressure settings. Save or update any unsaved tweaks first. Favorites, source paths and your current paint color stay local.
3. **Import pack…** creates a new collection. OxyLayer reuses a brush with the same name and settings, and numbers conflicting names to keep existing presets intact. The active brush stays unchanged until you choose a stroke.

Packs support 1–64 brushes and files up to 18 MiB. For larger libraries, export several collections.

### Textures and image tips

Try **Charcoal** for grain, **Spatter** for scattered dots or **Blossom** for rotating flower stamps. The preview uses a repeatable pattern. Each new stroke varies the marks independently, and undo and redo preserve the painted pixels.

1. Under **Texture**, choose **Import…** for a PNG, JPEG, WebP, BMP or TIFF file up to 32 MiB. Or choose **From layer** to use the selected raster layer before its transforms, mask and effects. Both sources can be up to 4096 pixels per side.
2. Use a shape on transparency or a dark mark on white. If any pixels are translucent, the tip uses alpha. Otherwise darker pixels deposit more paint. The tip keeps the source proportions and uses the current brush color. **Clear** removes the image tip.
3. In **Tip**, try 110% spacing to see individual stamps. Set size, angle and roundness there. The image defines the edge, so Hardness is disabled.
4. In **Texture**, adjust **Grain** and **Grain size** for a surface pattern fixed to the layer. **Scatter** sets the maximum offset from the path as a percentage of brush diameter. **Size jitter** randomly shrinks each mark and **Angle jitter** varies rotation in either direction.
5. Choose **Save…** to keep the settings and a grayscale tip up to 256 pixels on its longest side. The preset works without the source file. A project stores the painted pixels.

### Stroke smoothing

Press **B** for Brush or **E** for Eraser. Try drawing a quick circle with **Smoothing** on and **Stabilize** at 0%. Turn Smoothing off and draw the same circle to compare the straight segments between input positions.

- **Smoothing** starts on. It uses the next position to round curves and keeps sharp turns. A pause or release completes the last segment.
- Increase **Stabilize** to damp hand movement. Higher values make the brush trail the pointer. **Catch up while paused** lets the brush follow a stationary pointer. **Finish at cursor on release** extends the stroke to the final position. Turn either off to keep the corresponding lag.
- In **Stroke → Pen pressure**, enable **Size**, **Opacity**, **Flow**, **Grain** or **Scatter** independently. **Min size** sets the percentage of the brush diameter to retain at light pressure. Grain and Scatter scale up to the values in Texture. Pressure requires the device and platform to provide force data. A mouse or device without force data uses the slider values.
- Choose **Soft**, **Linear** or **Firm** for the pressure response. Drag the graph or adjust **At half pressure** to set the output at 50% input. A higher curve takes less force to reach the same strength. The curve affects every enabled pressure option. Older presets default to Linear and Normal blending.
- The editor remembers these settings locally. They apply to Brush and Eraser on images and masks. Undo removes one gesture. Clone Stamp, Healing Brush and Spot Repair keep their direct input.

## Retouch

Choose **Retouch** (✚) and a visible, unlocked image layer. To keep the original untouched, add a blank layer above it with **+** and turn on **Sample visible layers**. Hide that layer to compare your changes.

![Healing Brush adding a feather highlight on a separate layer](docs/images/retouch.png)

- **Spot Repair (J)** finds a nearby patch with a similar edge. Use a brush slightly larger than a small spot. If there is too little surrounding detail, reduce the size or choose a source with Heal.
- **Healing Brush (H)** transfers detail and adjusts its color to match the area around the brush.
- **Clone Stamp (S)** copies the sampled pixels directly.

For Heal and Clone, choose **Pick source** and click the canvas, or Alt-click (Option-click on Mac). Drag to paint. The crosshair marks the source. **Aligned** keeps the same offset between strokes. Turn it off to start each stroke at the original source.

Adjust **Size**, **Hardness** and **Opacity** in the inspector. The size is in layer pixels. Selections limit where the brush writes. Each stroke samples the image as it was when the stroke began and undoes in one step. Visible sampling includes layer effects and masks, before canvas-wide effects. Retouch writes raster pixels to the selected layer and leaves its mask intact.

## Adjustment layers

Select a layer and click **+ Adjustment** in Layers. Choose **Color** for sliders or **Effects** for Levels, Curves and filters. The new row changes the combined appearance of the layers below it. Higher layers stay untouched. Click the ◐ thumbnail to edit the settings again, or toggle visibility to compare.

- **Move** the row to change which layers it affects. Inside a group, an active adjustment combines the lower members of that group first and leaves the outside backdrop alone.
- **Clip to layer below** limits an adjustment to the base and its clipped overlays. Adding an adjustment above a member of a clipping stack places it above the whole stack. An adjustment has no silhouette to use as a clipping base.
- **Select an area** before adding an adjustment to turn that selection into its mask. Or use **Mask** in the inspector to add, invert or remove a mask. Paint white coverage with Brush and hide the effect with Eraser.
- **Opacity** controls the strength of the result. Blend modes mix the adjusted colors with the underlying image. Even blur and pixelation preserve the original transparency.

Save as **.oxy** to edit the adjustment later. Projects containing adjustment layers require a build that understands this layer type. Export PNG, JPEG or WebP for a flattened copy. SVG export cannot represent active adjustments.

## Adjust & Enhance

Select an unlocked layer or group and open **Color Adjustments**. Start with exposure, highlights and shadows. Choose **Layer** or **Group** to edit the selection, or **Canvas** to finish the whole composition. Press and hold **Hold to compare** to see the result without the current target’s edits.

![Curves and a vignette applied to a mountain illustration in the Effects inspector](docs/images/curves.png)

- **Levels** sets the input black and white points, midtone gamma and output range. The histogram samples the visible canvas output.
- **Curves** adjusts RGB together or red, green and blue separately. Click to add a point, drag to move it and right-click an interior point to remove it. Use **Reset channel** to start that channel over.
- **Effects** runs from top to bottom. Use **+ Add effect** for another Levels or Curves entry, Gaussian blur, Sharpen, Pixelate or Vignette. Reorder with the arrows, uncheck an effect to bypass it or lower **Mix** to blend it with the previous result.

Layer color adjustments and effects run before the layer mask, transform and blend. Canvas vignette and focus run after compositing, followed by canvas color adjustments and the canvas stack. A slider drag previews at reduced resolution on large images and counts as one undo step.

Save an **.oxy** project to keep the original pixels and editable settings. Older OXY1 projects open with their existing canvas effects. Older builds may discard new settings if they resave the file. **Export…** uses the full-resolution result before scaling.

## Design & Typography

Choose **Text** (T), click the canvas and type. Click again to position the caret, drag across letters to select them or edit the same text in the inspector. Press Enter for a new paragraph. Drag the blue handle on the right edge to wrap the text to a width. The box grows vertically as you type. Turn off **Wrap text** to return to automatic width.

- Open the font list to preview the first few letters of your text. Search by family, weight, style or PostScript name. Click a star to save a favorite on this computer. Adjust size, kerning, tracking, line height, baseline shift, paragraph gap and left, center or right alignment.
- Choose **Type on path** on a shape to add a text layer, or choose a shape in the Text inspector to bend an existing title. The text takes a copy of the first contour and its placement. Use **Offset**, **Reverse** and **Edit baseline nodes** to position the letters and reshape the curve independently. Text past either end continues along the tangent. **Detach** returns to straight text.
- **Convert to outlines** replaces the text layer with an editable path for node editing and Boolean operations. Duplicate the layer first to keep a live copy. Undo restores the text.

Each layer supports one face and style and up to 4,096 characters. Projects store installed font names without embedding font files. If a face is unavailable, OxyLayer warns you and uses the layer’s bundled fallback until you choose a replacement. The requested face stays in the project. Restart after installing fonts. Use Ubuntu Light or Hack Regular for portable editable projects, or export SVG outlines or a flattened image to preserve appearance.

![Selecting letters on an editable curved title in OxyLayer](docs/images/type-on-path.png)

![Two editable text layers and a gradient ellipse above a mountain illustration](docs/images/typography.png)

- Choose **Shape** (U), pick Rectangle, Ellipse or Star and drag on the canvas. Hold Shift for a square or circle. Drag in either direction and press Escape to cancel. Adjust corner radius, dimensions or star points in the inspector.
- Choose **Arrange** (V) to move, resize, rotate or flip a layer. Double-click the artwork to edit its contents again, or select the layer and click **Edit…** in Layers. Color adjustments and effects work on text and shapes. To paint a mask over text or shapes, put them in a group and add a group mask.

Save as **.oxy** to keep live text, shape geometry and styling. Open these projects with a build that supports Design & Typography. Older builds cannot read shape layers and may lose text styling. Export a PNG to share a flattened copy.

## Fills and layer styles

Select an unlocked shape or text layer and click **Edit…** in Layers. Scroll to **Fill**. Try the [Solstice example](crates/oxylayer-io/tests/fixtures/Solstice.svg) and select **Sun** to edit its colors.

- **Gradient** offers Linear, Radial and Angular fills. Click a preset or add a stop by clicking the color bar. Select a stop to change its color and alpha. Drag it or enter a percentage to move it. Click overlapping stops to cycle through them. **+ Stop** splits the widest gap. Use **−** to remove an interior stop, or **Reverse** to swap the direction of the colors.
- Enable **Edit on canvas** to drag the two endpoints and interior stops. With a radial fill, the first handle is the center and the second sets the radius. **Aspect** stretches the circle into an ellipse. Linear and radial fills can extend, repeat or mirror at their edges. **Fit to layer** restores automatic placement. Turn off canvas editing to resume node or text editing.
- **Pattern** repeats stripes, dots or checks. Set both colors, spacing and angle. Make one swatch transparent to reveal the layer below.
- Choose **Inside**, **Center** or **Outside** for the stroke of a closed shape. Use **Center** for open paths. Add a drop shadow, inner shadow or outer glow. **Copy style** and **Paste style** transfer fills, outlines and lighting between text and shapes. **Clear style** returns to the solid base color.

Save as **.oxy** to keep the styles editable. Older versions can discard these settings. Use PNG, WebP or JPEG to share the full rendered appearance.

![Moving gradient stops on the sun in the Solstice illustration](docs/images/gradient-editor.png)

## Editor

Drag the inner edge of Layers or Inspector to change its width. OxyLayer remembers the layout. Double-click an edge to restore its default width, or choose **View → Reset Workspace** to bring both panels back at their original widths.

The status bar offers a hint for the active tool. Click **Shortcuts** there, press **F1** or choose **View → Keyboard Shortcuts** for a quick reference.

- **Layers** shows previews in stacking order. Drag a name to reorder, double-click to rename or right-click for layer actions. Click the circle to change visibility or the padlock to prevent editing. Drag the opacity value or click to type a percentage.
- **Arrange** selects the top visible unlocked layer at the pointer. Text also responds in the spaces between letters. Use the Layers panel to select empty layers. Hold Alt (Option on macOS) to bypass snapping. Escape cancels a drag. Large canvases preview at reduced resolution during a drag and return to full resolution on release.
- **Inspector** follows the active tool. Undo and redo cover strokes, layer edits, transforms and effects together.
- **View** offers canvas navigation and controls to reopen Layers or Inspector. **File → Recent Projects** remembers the last eight opened or saved projects locally.

### Canvas navigation

Hold **R** and drag around the center of the workspace to turn the canvas. Hold **Shift** to snap to 15° increments. Release to keep the angle and continue with your current tool, or press **Esc** during the drag to cancel. For a precise angle, drag the degree value in the status bar or click it to type. **View** offers 90° turns and **Reset angle** returns the view to upright.

Scroll to zoom around the pointer. Pan with **Space** and a drag or scroll, or drag with the middle mouse button. On supported trackpads, scroll to pan, pinch to zoom and twist to rotate. Click **Fit** to see all four corners at the current angle, or click the zoom percentage for 100%.

Each open tab keeps its own view. Navigation leaves undo history, saved projects and exported images unchanged.

### Rulers, grid and guides

Turn on **View → Rulers** and drag from the top ruler onto the canvas for a horizontal guide, or from the left ruler for a vertical guide. The rulers follow the document axes as you rotate the view. At a quarter turn, the axes swap places. Cyan markers show guide positions and gold marks track the pointer.

- Choose **Arrange** (V) to drag a guide. Press **Esc** to cancel or drop it outside the canvas to remove it. You can paint across guides with the brush.
- Open **View → Grid and Guides…** to enter exact positions, lock guides or clear them all. **Apply** groups guide edits into a single Undo step. The same dialog sets grid spacing in pixels and the number of subdivisions. Zooming out hides closely spaced lines.
- With **Enable snapping** on in Arrange, moving layers can snap to visible grid lines and guides. Switch either target off in **Grid and Guides…**. Locked guides still snap. Hold **Alt** (**Option** on macOS) to bypass snapping while dragging.

Guide positions travel with each `.oxy` project. **Image Size** scales them with the artwork. **Canvas Size** and crops keep them aligned with the layers, even if a guide moves off canvas. Older builds can discard guides when resaving. Grid settings, visibility and locking stay local to the editor. All overlays stay out of image exports.

### Smart guides in Arrange

Press **V** and drag a layer between two others. Pink lines show when edges or centers line up. Amber labels measure the gaps in document pixels. When both gaps match, the two measurements turn mint green. You can also drag a layer to either end of a row or column to repeat the existing spacing.

- **Smart guides** is on by default in the Arrange inspector. Turn it off to hide these temporary marks and stop snapping to equal gaps. The editor remembers the setting locally.
- **Enable snapping** pulls the selection to the nearest match on each axis. Hold **Alt** (**Option** on macOS) to move freely while keeping the measurements visible. **Esc** cancels the move.
- Measurements use the transformed bounds of the selection, including transparent margins. Groups and multi-layer selections move as one frame. Only neighbors that share a row or column count toward spacing. Where there is no neighbor, the label shows the nearest canvas margin.

Zooming and rotating the view preserve the pixel distances. The marks disappear when you release the pointer and stay out of projects and exports.

### Advanced transforms in Arrange

Press **V** and select a layer. **Lock aspect ratio** starts on. Turn it off to enter **W** and **H** independently, drag a side handle to stretch one dimension or drag a corner to change both. Handles keep the opposite point fixed, even on a rotated or skewed layer. **Esc** cancels a drag.

- **Pivot** sets the fixed point for numeric resizing, rotation, skew and flips. Choose one of nine points, type X and Y percentages, or enable **Drag on canvas** and move the gold crosshair. Moving the pivot keeps the artwork in place. Switch off **Drag on canvas** to use a handle underneath the crosshair.
- **Skew** tilts the layer along its local horizontal axis by up to 80° in either direction. **Reset** restores the original dimensions, orientation and center pivot at the current layer center.
- Use **Presets** to save the scale factors, flips, rotation, skew and pivot of one layer. Type a name and choose **Save**. Click a saved name to apply it around the corresponding point on another layer or selection. Enter an existing name to **Update** it. Presets and the aspect lock stay local to the editor.
- **Groups and multiple layers** use a shared frame around their current bounds. Pick a selection pivot, set the relative rotation and skew, then choose **Apply** to commit both angles in one Undo step. The frame recalculates after each transform. The selection pivot is temporary. Each layer keeps its own editable pivot in the project.

### Keyboard shortcuts

| Action | Windows and Linux | macOS |
| --- | --- | --- |
| Keyboard Shortcuts | F1 | F1 |
| New | Ctrl+N | Command+N |
| Open | Ctrl+O | Command+O |
| Close tab | Ctrl+W | Command+W |
| Place Image | Ctrl+Shift+P | Command+Shift+P |
| Image Size | Ctrl+Alt+I | Command+Option+I |
| Canvas Size | Ctrl+Alt+C | Command+Option+C |
| Show or hide rulers | Ctrl+R | Command+R |
| Show or hide grid | Ctrl+' | Command+' |
| Show or hide guides | Ctrl+; | Command+; |
| Cut / Copy | Ctrl+X / Ctrl+C | Command+X / Command+C |
| Copy Merged | Ctrl+Shift+C | Command+Shift+C |
| Paste / Paste in Place | Ctrl+V / Ctrl+Shift+V | Command+V / Command+Shift+V |
| Move selected pixels | V, drag inside selection | V, drag inside selection |
| Arrange / Brush / Eraser / Eyedropper | V / B / E / I | V / B / E / I |
| Fill / Gradient | F / G | F / G |
| Snap / cancel gradient drag | Shift / Esc | Shift / Esc |
| Text / Shape / Pen | T / U / P | T / U / P |
| Finish open path / undo last point / cancel | Enter / Backspace / Esc | Return / Delete / Esc |
| Rectangle / Lasso / Wand / Crop | M / L / W / C | M / L / W / C |
| Open / apply Quick Mask | Q | Q |
| Add / subtract in Quick Mask | B / E | B / E |
| Apply / cancel Quick Mask | Enter / Esc | Return / Esc |
| Select all / Deselect | Ctrl+A / Ctrl+D | Command+A / Command+D |
| Invert selection | Ctrl+Shift+I | Command+Shift+I |
| Clear selected pixels | Delete | Delete |
| Apply / cancel crop | Enter / Esc | Return / Esc |
| Nudge 1 px / 10 px | Arrows / Shift+arrows | Arrows / Shift+arrows |
| Spot Repair / Healing Brush / Clone Stamp | J / H / S | J / H / S |
| Swap / reset paint colors | X / D | X / D |
| Sample while brushing | Alt-click | Option-click |
| Brush size | [ and ] | [ and ] |
| Search layers | Ctrl+F | Command+F |
| Toggle layer / select range in Layers | Ctrl+click / Shift+click | Command+click / Shift+click |
| Group / ungroup | Ctrl+G / Ctrl+Shift+G | Command+G / Command+Shift+G |
| Toggle clipping mask | Ctrl+Alt+G | Command+Option+G |
| Layer via Copy / Duplicate layers | Ctrl+J | Command+J |
| Rename / delete layer | F2 / Delete | F2 / Delete |
| Undo / redo | Ctrl+Z / Ctrl+Shift+Z | Command+Z / Command+Shift+Z |
| Save | Ctrl+S | Command+S |
| Save As | Ctrl+Shift+S | Command+Shift+S |
| Export | Ctrl+E | Command+E |
| Pan canvas | Space+drag or middle-button drag | Space+drag or middle-button drag |
| Rotate view / snap to 15° | R+drag / Shift+R+drag | R+drag / Shift+R+drag |
| Zoom at pointer | Scroll wheel | Scroll wheel |
| Zoom in / out | Ctrl + plus / minus | Command + plus / minus |
| Fit canvas / 100% zoom | Ctrl+0 / Ctrl+1 | Command+0 / Command+1 |

## Build from source

Install Rust with [rustup](https://rustup.rs/). The repository pins the toolchain. On Linux use an X11 or Wayland session, a graphics driver, and a desktop file chooser.

```sh
cargo run --locked -p oxylayer-app
cargo test --locked --workspace
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the CI checks and release workflow. Licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
