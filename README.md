# Flare

A Fireworks-style app for web and UI design where every drawn shape stays editable.

## Run

One-time setup, then start:

    cd ui
    npm run setup
    npm start

- `npm run app` builds `Flare.app` and a disk image into `target/release/bundle/`.
- `npm run check` runs the build, format, lint, tests and the licence check.

The app is signed only ad hoc and is not notarized, so another Mac will warn before opening it.

## What it does

- **Draw:** rectangles with live corner radius, ellipses, polygons, stars, lines, pen paths,
  pencil and brush strokes, point and box text, placed pictures with non-destructive crop.
- **Edit:** select, move, resize, rotate, flip, exact numbers, edit points, group, align,
  distribute, order, layers and sublayers, unlimited undo with a history list.
- **Paint:** solid, linear and radial fills and strokes, opacity, eyedropper, swatches.
- **Canvas:** rulers, guides, grid, snapping, pixel preview, trim, dark and light theme.
- **Files:** `.fl.png` (a normal PNG that keeps the editable drawing), PNG and JPEG export at
  any scale, autosave and recovery, recent files, drag and drop, paste from other apps.

## Controls

| Action | How |
|---|---|
| Tools | V pointer, A points, R rectangle, E ellipse, Q polygon, S star, N line, P pen, Y pencil, B brush, T text, G gradient, C crop, I eyedropper, H hand, Z zoom |
| Pan | Two-finger scroll, or drag with space or the middle button |
| Zoom | Pinch, ⌘ scroll, ⌘+ and ⌘−; ⌘0 fit, ⌘1 actual size |
| Modifiers | Shift keeps proportions or angles; Option draws from the centre or duplicates |
| Nudge | Arrow keys, with Shift for 10 pixels |

Other shortcuts are shown in the menus. 100% means one drawing pixel is one screen point.

## Limits

- Fireworks `.fw.png` files open as a flat picture. Their layers and objects are not imported.
- Text uses only the fonts it names, so characters a font lacks may not appear.
- Canvases over 16,384 pixels a side or about 67 million pixels get a smaller preview, and
  cannot be exported at full size.
- Groups and sublayers nest at most 24 deep.
- Saved swatches, automatic updates and notarization are not built.

## Layout

| Folder | Job |
|---|---|
| `crates/model` | Document and objects |
| `crates/edit` | Selection, tools, commands, undo |
| `crates/render` | Drawing with `vello_cpu` |
| `crates/text` | Text layout into outlines |
| `crates/format` | `.fl.png`, pictures, Fireworks files |
| `crates/wasm` | What the interface's worker calls |
| `apps/desktop` | Tauri window, menus, files, fonts, clipboard |
| `ui` | TypeScript interface |
| `prototypes/m0` | The milestone 0 rendering test |

## License

Flare is free software, licensed under the
[GNU Affero General Public License, version 3 or later](LICENSE).

What you make with Flare is yours: your drawings and exported pictures are not covered by this
license.
