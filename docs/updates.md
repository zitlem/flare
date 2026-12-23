# Turning on automatic updates

Updates are built into the app but switched off. A normal build contains no updater and
contacts nothing. To switch them on:

1. Make a signing key pair, once, and keep the private key and its password somewhere safe.
   Losing it means installed copies can no longer be updated.

       cd ui && npx tauri signer generate -w ~/.tauri/flare.key

2. Put the **public** key into `apps/desktop/tauri.updates.conf.json` in place of
   `PUT THE PUBLIC KEY HERE`.
3. Decide where releases are published. The file points at this repository's GitHub releases,
   which works only if the repository (or wherever you publish) is readable without signing in.
4. Build with the feature and the key:

       export TAURI_SIGNING_PRIVATE_KEY="$(cat ~/.tauri/flare.key)"
       export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="…"
       cd ui && npm run app -- --features updates --config apps/desktop/tauri.updates.conf.json

5. Publish the packages, their `.sig` files and a `latest.json` naming the version, notes and,
   for each platform, the download address and signature. The format is described at
   https://v2.tauri.app/plugin/updater/#static-json-file
6. Raise `version` in `apps/desktop/tauri.conf.json` for every release.

On a Mac, updates of an app that is not notarized may still be stopped by Gatekeeper; an Apple
Developer ID fixes that.
