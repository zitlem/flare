# Flare

A Fireworks-style app for web and UI design where every drawn shape stays editable.
Built so far: milestone 1, the app shell. There are no
drawing tools and no saving yet.

## Run

One-time setup, then start:

    cd ui
    npm run setup
    npm start

`npm run check` runs format, lint, tests and a build.

## Controls

| Action | How |
|---|---|
| New drawing, sample drawing, close tab | ⌘N, ⇧⌘N, ⌘W |
| Pan | Two-finger scroll, or drag with space or the middle button |
| Zoom | Pinch, ⌘ scroll, ⌘+ and ⌘− |
| Fit canvas, actual size | ⌘0, ⌘1 |
| Next and previous tab | ⇧⌘] and ⇧⌘[ |

100% means one drawing pixel is one screen point (two device pixels on a Retina screen).

## Layout

| Folder | Job |
|---|---|
| `crates/model` | Document and objects |
| `crates/render` | Drawing with `vello_cpu` |
| `crates/wasm` | What the interface's drawing worker calls |
| `apps/desktop` | Tauri window and menus |
| `ui` | TypeScript interface; drawing runs in a worker |
| `prototypes/m0` | The milestone 0 rendering test |
