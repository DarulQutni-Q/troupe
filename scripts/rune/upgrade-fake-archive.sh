#!/usr/bin/env bash
# Builds and signs the upgrade test's fake Rune archive (step 6 of upgrade-test.sh): its
# `troupe-rune` exits 1 at once, its `troupe-server` and layout are the candidate's. Run it in
# its own step, before anything from the candidate runs, so the updater key never reaches the
# test. Nothing from the candidate is executed here: only its server binary is copied.
#
#   TAURI_SIGNING_PRIVATE_KEY=... scripts/rune/upgrade-fake-archive.sh <candidate archive> <out dir>
#
# The fake's version: on a nightly candidate 0.0.1 (older, so the candidate's own archive is
# the "new good" one), on a stable candidate the candidate's version (stable runs only its own).
# Writes <out dir>/troupe-rune-<v>-linux-x64.tar.gz and its .sig. `TAURI_SIGNER` is the command
# that runs `tauri signer` (default `npx --yes @tauri-apps/cli@2.12.2`).
set -euo pipefail

archive=${1:?candidate archive}
out=${2:?out dir}
[[ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]] || { echo "TAURI_SIGNING_PRIVATE_KEY is not set" >&2; exit 2; }

is_nightly() {
  local core=${1%%+*} pre=""
  [[ "$core" == *-* ]] && pre=${core#*-} core=${core%%-*}
  [[ "$pre" == nightly* ]] && return 0
  local patch=${core##*.}
  [[ "$patch" =~ ^[0-9]+$ && "$patch" != 0 ]]
}

version=$(tar -xzOf "$archive" VERSION | tr -d '[:space:]')
if is_nightly "$version"; then fake_version=0.0.1; else fake_version=$version; fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/stage" "$out"
printf '#!/bin/sh\nexit 1\n' > "$work/stage/troupe-rune"
tar -xzf "$archive" -C "$work/stage" troupe-server
printf '%s\n' "$fake_version" > "$work/stage/VERSION"
chmod 0755 "$work/stage/troupe-rune" "$work/stage/troupe-server"
fake="$out/troupe-rune-$fake_version-linux-x64.tar.gz"
tar --owner=0 --group=0 --numeric-owner -czf "$fake" -C "$work/stage" troupe-rune troupe-server VERSION

# shellcheck disable=SC2086 # TAURI_SIGNER is a command line
if ! timeout 300 ${TAURI_SIGNER:-npx --yes @tauri-apps/cli@2.12.2} signer sign "$fake" > "$work/sign.out" 2>&1 ||
  [[ ! -s "$fake.sig" ]]; then
  echo "cannot sign the fake archive:" >&2
  tail -n 5 "$work/sign.out" >&2
  exit 1
fi
echo "fake archive: $(basename "$fake") (candidate $version)"
