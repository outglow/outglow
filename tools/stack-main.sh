#!/usr/bin/env bash
# Points every workspace at the main branch of the Zigbee stack
# (https://github.com/outglow/zigbee) instead of the revision Cargo.toml pins,
# and updates the lock files: the nightly job stack-main of ci.yml runs the
# bulb's tests, builds the image and runs the scenarios on it, so a change of
# the stack that breaks the bulb shows before it reaches the pinned revision.
# Not for commits: `git checkout -- '*Cargo.toml' '*Cargo.lock'` undoes it.
set -euo pipefail

cd "$(dirname "$0")/.."
url=https://github.com/outglow/zigbee
manifests=(Cargo.toml crates/bulb-tc32/Cargo.toml emulator/rs/scenarios/Cargo.toml emulator/rs/web/Cargo.toml)
sed -E -i "s#git = \"$url\", rev = \"[0-9a-f]+\"#git = \"$url\", branch = \"main\"#" "${manifests[@]}"
for ws in Cargo.toml crates/bulb-tc32/Cargo.toml emulator/rs/Cargo.toml emulator/rs/web/Cargo.toml; do
  cargo update --manifest-path "$ws" -p zigbee
done
git -c core.pager=cat diff --stat -- '*Cargo.toml' '*Cargo.lock'
grep -h -m1 -o "git+$url?branch=main#[0-9a-f]*" Cargo.lock
