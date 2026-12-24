# Flare

A Fireworks-style app for web and UI design where every drawn shape stays editable.

## Run

One-time setup, then start:

    cd ui
    npm run setup
    npm start

- `npm run app` builds packages for the system it runs on into `target/release/bundle/`:
  `Flare.app` and a disk image on a Mac, NSIS and MSI installers on Windows, deb, rpm and
  AppImage on Linux. The "build packages" workflow builds all three when run by hand on
  GitHub, the Mac one for Apple Silicon. The Windows one has had a short
  hand test; the Linux one has never been run.
- `npm run check` runs the build, format, lint, tests and the licence check.

The app is signed only ad hoc and is not notarized, so another Mac will warn before opening it.

## What it does

- **Draw:** rectangles with live corner radius, ellipses, polygons, stars, lines, Auto Shapes
  with handles on the canvas (arrows, callouts, rounded, beveled and chamfered rectangles, tabs,
  doughnut, pie, L-shape, smart polygon, spiral, connector and measure lines), pen paths,
  pencil and brush strokes, point and box text, placed pictures with non-destructive crop.
- **Edit:** select, move, resize, rotate, flip, exact numbers, edit points, group, align,
  distribute, order, layers and sublayers, unlimited undo with a history list and undo and redo
  buttons.
- **Paint:** solid fills and strokes; linear, radial, ellipse, rectangle, cone, contour, satin,
  starburst, bars, folds, ripples, waves and pinch gradients, with handles on the canvas; opacity, eyedropper, swatches, your own saved swatches, dashes,
  caps, joins, arrowheads, blend modes, live shadow, glow, blur, color adjust, bevels, emboss, solid shadow, levels, curves,
  hue and saturation, color fill, sharpen, noise and motion, radial and zoom blur, and the
  layer styles stroke, gradient and pattern overlay, satin and spread; curves are drawn by dragging, saved styles.
- **Build up:** union, subtract, intersect and exclude that stay editable, masks, symbols, pages
  with a shared master page, outline stroke, soft brush edges, brush tips in the Fireworks categories, an image hose with built-in shapes
  or your own picture, generated textures, convert to path, text on a path, pattern fills,
  bevel, and masks you paint on any object.
- **Text:** left, centre, right and justified, underline; auto kerning and kerning of chosen
  letters, letter spacing, leading as a multiple or in pixels, vertical columns either way, and
  smooth, crisp, strong or no anti-aliasing; parts of one text can have their own
  font, weight, slant, size, color and underline;
  right-to-left and complex scripts.
- **Bitmaps:** paint, erase, fill, rectangle and lasso selection, magic wand, feather, flatten a
  selection to a bitmap, nine-slice scaling of placed pictures. Selections, painting, filling
  and erasing also work on placed pictures: paint goes on a layer over the picture and erasing
  hides with a mask, so the picture itself is never changed. Oval marquee and polygon lasso.
- **Tweening:** the steps between instances of a symbol (place, size, turn, opacity and
  effects), side by side or one to a state for animation.
- **Buttons and behaviors:** button symbols with Up, Over and Down states and a link, and
  rollovers on slices; HTML export swaps them with a style sheet, without scripts.
- **Commands:** run your own JavaScript on the drawing, sandboxed with no file or network
  access, stopped if it runs too long, and undone in one step; history steps can be saved as a
  command.
- **Languages:** English, Russian and Spanish (View > Language), following the system's
  language at first. The words are in `ui/src/lang/`.
- **Find and check:** Find and Replace over words, fonts, colors and links, on every page or
  in the selection; spell checking with the macOS checker and its dictionaries.
- **Edit paths:** knife, join, reshape, skew, distort; distances to neighbours show while
  dragging, and things snap to equal spacing.
- **Slices:** mark parts of the canvas and export them all at once. A slice can keep its own
  export settings. They also export as an HTML table that puts the page back together, or as
  one sprite sheet with its CSS. Slices and hotspots carry a link, alternate text and target,
  which HTML exports use.
- **Optimize:** PNG-8 and GIF with a chosen number of colors, dithering and on-off or partial
  transparency over a matte color; compare one, two or four settings side by side with their
  file sizes.
- **Canvas:** rulers, guides, grid, snapping, pixel preview, fit canvas to contents, dark and light theme.
  Canvas size anchors the drawing to any of nine places; Image size scales the whole drawing,
  line widths, type and effects included, and everything stays editable. Sizes show in pixels, inches,
  centimeters, millimeters, points or picas, at a resolution saved in the file.
- **Print:** this page or all pages, at actual size or fitted to the paper.
- **Photoshop and PDF:** PSD files open with layers, groups, masks, blend modes and editable
  text; PDF and PDF-based Illustrator files open with pages, layers, paths, text, gradients,
  clipping and pictures. Export writes a layered PSD, or a PDF that keeps shapes and text as
  vectors.
- **Import:** SVG files open, or are placed, as editable shapes, paths, text, gradients,
  groups and pictures.
- **Files:** `.fl.png` (a normal PNG that keeps the editable drawing), PNG, JPEG, WebP and GIF
  export at any scale, SVG export, copy as SVG or CSS, autosave and recovery, recent files, paste from other apps. A file dropped on the tabs opens;
  dropped on a drawing it is placed in it.

- **Art:** File > New from Template starts a card, invitation, poster or flyer on Letter or A4. Template
  artwork comes from the downloaded clipart. The
  Library panel holds clipart to click or drag onto the page, and keeps your own pieces; Download
  clipart fetches the full set from [Crayon Box](https://github.com/zitlem/crayon-box) once,
  and it then works offline. Clipart, your own
  pieces, settings, recent files and autosaves are kept in a `Flare` folder in your home folder. Modify >
  Picture to Shapes traces a picture into editable shapes with
  [VTracer](https://github.com/visioncortex/vtracer) (MIT or Apache-2.0).

- **Animate:** frames show in a strip under the canvas; Modify > Add Motion makes a selection bounce,
  sway, pulse, spin, fly in or fade. Save As writes an animated GIF or PNG, or an MP4.

## AI control

An AI agent such as Claude Code can draw in the open window, using the Model Context Protocol.
It is off until you turn it on in **View > AI Control**, where you also choose the one folder it
may open and save files in, and copy the command that connects it (`flare mcp`). It asks you
before replacing a file. It cannot use system windows, print, quit Flare or change these
settings.

A test fails when a command, menu item, tool or engine function is added that an agent cannot
reach (`cargo test` and `npm test`). `npm run e2e` tries the features in the built app.

## Controls

| Action | How |
|---|---|
| Tools | V pointer, A points, R rectangle, E ellipse, Q polygon, S star, N line, P pen, Y pencil, B brush, T text, G gradient, C crop, K knife, O reshape, ' distort, J paint, D eraser, F fill, M marquee, L lasso, W wand, X slice, I eyedropper, H hand, Z zoom. Change them in View > Tool Keys |
| Pan | Two-finger scroll, or drag with space or the middle button |
| Zoom | Pinch, ⌘ scroll, ⌘+ and ⌘−; ⌘0 fit, ⌘1 actual size |
| Modifiers | Shift keeps proportions or angles; Option draws from the centre or duplicates |
| Nudge | Arrow keys, with Shift for 10 pixels |

Other shortcuts are shown in the menus and can be changed in View > Menu Shortcuts. View > Panels
reorders, hides and moves the side panels; drag their edge to resize them. The buttons above them float
the panels over the drawing or show them as tabs, and clicking a heading closes its section.
File > Save As saves the editable drawing or a picture copy, and Modify > Make Colouring Page makes
an outline copy to colour in. 100% means one drawing pixel is one screen point.

## Limits

- Fireworks `.fw.png` files open with their objects: shapes, paths, text, groups, bitmaps,
  masks, symbols, hotspots and slices, layers, pages and states. Tested against drawings
  scripted in Fireworks CS6 (`crates/format/tests/fireworks`) and a small set of hand-made
  one-page documents, which were mostly pictures, lines and text.
  The links of hotspots and slices are
  not read, brush-tip shapes are approximated by Flare's own brushes. Third-party filters,
  Photoshop Live Effects inside Fireworks files, and the Tint blend mode are left out. The original file is never written over.
- Text needs the fonts it was made with. Without them another font stands in, which can move
  line breaks; Flare says which are missing when it opens a file.
- When a font lacks a script, a system font for that script is used. Emoji are not drawn.
- Canvases over 16,384 pixels a side or about 67 million pixels get a smaller preview, and
  cannot be exported at full size.
- Groups and sublayers nest at most 24 deep.
- Automatic updates are built in but switched off until there are signing keys and somewhere
  to publish releases; see [docs/updates.md](docs/updates.md). Notarization is not built.
- Panels float inside Flare's window, not as separate system windows. Spell checking is
  only on macOS. Windows has had little testing and Linux none.
- Distort works on vector objects, which become plain paths. Convert text to a path first;
  pictures cannot be distorted.
- A mask stretches with its object's box, so cropping a masked picture moves the mask with the
  frame rather than the picture.
- To style part of a text, select the characters while typing, click elsewhere, then use the
  panel. The typing box itself shows one style.
- Painting works on bitmaps of up to about 16 million pixels.
- Text on a path uses the first line and starts where the path starts.
- Text is exported to SVG as outlines. Bevels in CSS are only approximated. SVG export and
  Copy CSS leave out the newer effects (filters and layer styles).
- PSD, PDF and Illustrator import has not been tried on files from Photoshop or Illustrator.
- To change a symbol, double-click an instance; its page opens. Choose your page again to go back.

## Layout

| Folder | Job |
|---|---|
| `crates/model` | Document and objects |
| `crates/edit` | Selection, tools, commands, undo |
| `crates/render` | Drawing with `vello_cpu` |
| `crates/text` | Text layout into outlines |
| `crates/format` | `.fl.png`, pictures, and Fireworks, SVG, PSD and PDF files |
| `crates/script` | Running the person's scripts |
| `crates/wasm` | What the interface's worker calls |
| `apps/desktop` | Tauri window, menus, files, fonts, clipboard |
| `ui` | TypeScript interface |
| `prototypes/m0` | The milestone 0 rendering test |

## License

Flare is free software, licensed under the
[GNU Affero General Public License, version 3 or later](LICENSE).

What you make with Flare is yours: your drawings and exported pictures are not covered by this
license.
