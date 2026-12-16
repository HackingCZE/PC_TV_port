#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if ! command -v cargo >/dev/null && [[ -f "$HOME/.cargo/env" ]]; then
    source "$HOME/.cargo/env"
fi
if [[ -n "${PC_TV_INSTANCE:-}" ]]; then
    [[ "$PC_TV_INSTANCE" =~ ^[a-zA-Z0-9_-]{1,40}$ ]] || { echo "Invalid PC_TV_INSTANCE" >&2; exit 1; }
    base="$HOME/.cache/pc-tv-$PC_TV_INSTANCE"
    export PC_TV_PHONE_PORT="${PC_TV_PHONE_PORT:-$((18000 + $(printf %s "$PC_TV_INSTANCE" | cksum | cut -d" " -f1) % 10000))}"
    export XDG_CONFIG_HOME="$base/config" XDG_DATA_HOME="$base/data" CARGO_TARGET_DIR="$base/target"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/pc-tv-port/target}"
# Development runs show redraws per second in the title. PC_TV_FPS=0 hides them.
export PC_TV_FPS="${PC_TV_FPS:-1}"

cargo build --workspace --locked
"$CARGO_TARGET_DIR/debug/tv-service" &
service_pid=$!
trap 'kill "$service_pid" 2>/dev/null || true; wait "$service_pid" 2>/dev/null || true' EXIT
"$CARGO_TARGET_DIR/debug/tv-ui"
