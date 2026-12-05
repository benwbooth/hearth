#!/usr/bin/env bash
# Builds the Rust helpers (helpers-rs/, debug) and links each helper's name
# to the binary in helpers-rs/target/links/, which test-session.sh and
# `nix develop` put ahead of helpers/ on PATH. Prints that directory.
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
# pipewire-sys needs pkg-config and libclang: the dev shell has them.
if [ -z "${IN_NIX_SHELL:-}" ]; then exec nix develop "$repo" -c "$0" "$@"; fi
cd "$repo/helpers-rs"
systemd-run --user --scope --quiet -p MemoryMax=16G -- nice cargo build -q >&2
links=$repo/helpers-rs/target/links
rm -rf "$links"; mkdir -p "$links"
for n in $(target/debug/hearth-helpers --list); do
  ln -s ../debug/hearth-helpers "$links/$n"
done
# What helpers find beside their links in the installed package
# (share/hearth/{launch,wlogout,menus}): the checkout's own, for dev builds.
for d in launch wlogout menus; do ln -sfn "../../$d" "$repo/helpers-rs/target/$d"; done
echo "$links"
