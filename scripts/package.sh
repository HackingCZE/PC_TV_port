#!/usr/bin/env bash
# Build target/pc-tv-<version>-amd64.tar.gz and its checksum, the files a
# GitHub release needs so that Settings → Updates can install it.
set -euo pipefail
cd "$(dirname "$0")/.."
if ! command -v cargo >/dev/null && [[ -f "$HOME/.cargo/env" ]]; then
    source "$HOME/.cargo/env"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/pc-tv-port/target}"
cargo build --release --workspace --locked
version=$("$CARGO_TARGET_DIR/release/tv-ui" --version)
file="pc-tv-$version-amd64.tar.gz"
mkdir -p target
# The system folder is the part that image/update-system.sh applies as root.
tar -czf "target/$file" --owner=0 --group=0 --transform 's,^image,system,' \
    image/system.sh image/update-system.sh image/update-debian.sh image/install-chrome.sh image/session.sh \
    image/ssh.sh image/open-partition.sh image/pctv image/terminal.py image/stopped.py image/packages.txt image/firmware.txt \
    -C "$CARGO_TARGET_DIR/release" tv-ui tv-service
cd target
sha256sum "$file" | tee "$file.sha256"
ls -lh "$file"
