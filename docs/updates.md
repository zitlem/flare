# Turning on automatic updates

A build made without the signing key contains no updater and contacts nothing. To switch
updates on:

1. Run `scripts/setup-signing.sh` once, in a terminal. It makes the key, adds it to this
   repository's secrets, backs it up in the private `flare-signing` repository and puts the
   public half in `apps/desktop/tauri.updates.conf.json`. Keep the password safe: without it
   and the key, installed copies can no longer be updated.
2. Commit that file.
3. Raise the version and push its tag. The release workflow builds with the updater, signs the
   packages and writes `latest.json` to the release tagged `updates`, which installed copies
   read from **Help > Check for Updates**.

The first version built this way still has to be installed by hand.

On a Mac, updates of an app that is not notarized may still be stopped by Gatekeeper; an Apple
Developer ID fixes that.
