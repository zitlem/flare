#!/bin/bash
# Makes the key that signs Flare updates, gives it to GitHub's release workflow and backs it
# up in a private repository. Run it yourself in a terminal: it asks for a password, which
# goes to no one else. Keep the password in your password manager; without it and the key,
# installed copies can no longer be updated.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
key="$HOME/.tauri/flare.key"
repo=zitlem/flare
backup=zitlem/flare-signing

[ "$(gh repo view "$backup" --json visibility -q .visibility)" = PRIVATE ] || { echo "$backup is not private; stopping."; exit 1; }

if [ -f "$key" ]; then
  echo "Using the key already at $key"
else
  echo "Choose a password for the new key (not empty)."
  mkdir -p "$(dirname "$key")"
  (cd "$root/ui" && npx tauri signer generate -w "$key")
fi

gh secret set TAURI_SIGNING_PRIVATE_KEY --repo "$repo" < "$key"
echo "Now the same password again, for GitHub."
gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --repo "$repo"

work=$(mktemp -d)
gh repo clone "$backup" "$work" -- -q
cp "$key" "$key.pub" "$work/"
git -C "$work" add flare.key flare.key.pub
git -C "$work" diff --cached --quiet || git -C "$work" commit -qm "Flare update signing key"
git -C "$work" push -q
rm -rf "$work"

# The public half is built into the app, and is no secret.
python3 - "$root/apps/desktop/tauri.updates.conf.json" "$key.pub" <<'PY'
import json, sys
config, public = sys.argv[1:]
data = json.load(open(config))
data["plugins"]["updater"]["pubkey"] = open(public).read().strip()
open(config, "w").write(json.dumps(data, indent=2) + "\n")
PY
echo "Done. Commit apps/desktop/tauri.updates.conf.json, or ask Claude to."
