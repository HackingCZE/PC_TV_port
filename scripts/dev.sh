#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if ! command -v cargo >/dev/null && [[ -f "$HOME/.cargo/env" ]]; then
    source "$HOME/.cargo/env"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/pc-tv-port/target}"
# Development runs show redraws per second in the title. PC_TV_FPS=0 hides them.
export PC_TV_FPS="${PC_TV_FPS:-1}"

cargo build --workspace --locked
"$CARGO_TARGET_DIR/debug/tv-service" &
service_pid=$!
trap 'kill "$service_pid" 2>/dev/null || true; wait "$service_pid" 2>/dev/null || true' EXIT
"$CARGO_TARGET_DIR/debug/tv-ui"
