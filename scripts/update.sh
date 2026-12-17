#!/usr/bin/env bash
# Explicitly stage a chosen PC TV release on a Linux machine with the build dependencies.
set -euo pipefail
tag=${1:-}
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[A-Za-z0-9.-]+)?$ ]] || {
    echo 'Usage: bash scripts/update.sh v0.1.0-alpha.2' >&2
    exit 2
}
base="${XDG_DATA_HOME:-$HOME/.local/share}/pc-tv-port"
mkdir -p "$base/releases"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git init -q "$work"
git -C "$work" fetch --no-tags --depth=1 https://github.com/HackingCZE/PC_TV_port.git "refs/tags/$tag"
git -C "$work" checkout -q --detach FETCH_HEAD
grep -Fxq "version = \"${tag#v}\"" "$work/Cargo.toml" || { echo "Tag and package version differ" >&2; exit 1; }
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/pc-tv-release/target}"
cargo build --manifest-path "$work/Cargo.toml" --locked --release --workspace
release=$(mktemp -d "$base/releases/$tag.XXXXXXXX")
install -m755 "$CARGO_TARGET_DIR/release/"{tv-ui,tv-service} "$release/"
ln -s "$release" "$release/current"
mv -Tf "$release/current" "$base/current"
echo "Staged $tag. Restart the TV session when ready."
