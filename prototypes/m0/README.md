# Milestone 0: rendering prototype

Question: can a Rust renderer compiled to WebAssembly pan and zoom 1,000 shapes smoothly on
this Mac? **Yes.** Measured 2026-12-22 on a Mac mini M4 (16 GB, 1080p 60 Hz display), inside
the Tauri (WebKit) window.

## Run

One-time setup, from this folder:

    npm install
    cargo install wasm-bindgen-cli --version 0.2.130 --root .tools --locked

Then `npm start` to try it (drag or scroll to pan, pinch or Cmd+scroll to zoom), or
`npm run bench` to measure (about 10 minutes; the window must stay visible and the display
awake, for example `caffeinate -d npm run bench`). Results go to `results/`.

## Scene

Rounded rectangles, circles, stars and curved blobs; some translucent, one in five with a
linear gradient, half stroked. Every frame is redrawn from the objects (nothing is cached or
flattened). Shapes outside the view are skipped.

## Results, 1,000 shapes

Frame time in ms (95th percentile, drawing plus copying to the canvas) / frames per second.
The worst of four motions is shown: pan with all shapes visible, pan at 4x, zoom 0.5x to
32x, pan at 32x.

| Renderer | 1600x892 | 3200x1784 |
|---|---|---|
| Vello CPU 0.5 | 7 ms / 60 fps | 11 ms / 60 fps |
| Vello GPU 0.5 (WebGL2) | 6 ms / 60 fps (1 late frame) | 7 ms / 60 fps |
| tiny-skia 0.12 | 24 ms / 54 fps | 54 ms / 20 fps |

A frame has 16.7 ms. GPU frame times do not include all of the graphics card's work; with a
wait for it added, the worst 95th percentile was 8 ms at 1600x892 and 12 ms at 3200x1784.

## Headroom, 10,000 shapes, all visible

| Renderer | 1600x892 | 3200x1784 |
|---|---|---|
| Vello CPU | 20 fps | 11 fps |
| Vello GPU | 22 fps | 14 fps |
| tiny-skia | 6 fps | 2 fps |

## Recommendation

Use **Vello CPU** in place of tiny-skia: it passes with room to spare, needs no graphics
card, and can also be built natively for export. Vello GPU has similar drawing calls, so it
remains the fallback.

## Not covered

- One run, one Mac. 3200x1784 was drawn on a 1x display, so a real Retina screen is untested.
- No text, images, effects, blend modes or masks in the scene.
- Trackpad feel was not tested; only the automatic motions were measured.
- Drawing runs on the interface thread. The app should move it to a worker.
- Vello is before 1.0. Vello CPU 0.5 says complex filter graphs are unsupported and panic,
  which matters for 2.0 live effects and the "never panic" rule.
