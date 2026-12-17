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
# PC_TV_SETUP is left unset, so a new configuration starts with the setup wizard. PC_TV_SETUP=0 skips it.

# WSL NAT needs a listener on the Windows LAN interface. HTTPS passthrough is the default.
if [[ -n "${WSL_DISTRO_NAME:-}" ]] && command -v cargo.exe >/dev/null; then
    # Fall back to the desktop CRT from standalone Build Tools.
    for crt in "/mnt/c/Program Files (x86)/Microsoft Visual Studio/"*/BuildTools/VC/Tools/MSVC/*/lib/x64/msvcrt.lib; do
        if [[ -f "$crt" ]]; then
            export LIB="$(wslpath -w "$(dirname "$crt")")"
            export WSLENV="LIB/w${WSLENV:+:$WSLENV}"
        fi
    done
    if cargo.exe build --locked -p tv-lan --target-dir target/windows; then
        export PC_TV_LAN_HELPER="$PWD/target/windows/debug/tv-lan.exe"
        export PC_TV_CERT_EXPORT="$PWD/target/pc-tv-root.crt"
    else
        echo "Windows helper unavailable. Phone pairing requires Windows Rust and MSVC." >&2
    fi
fi
# Also support an unpacked libssl-dev in an isolated development cache.
if [[ -d "$CARGO_TARGET_DIR/../ssl/link" ]]; then
    export OPENSSL_LIB_DIR="$CARGO_TARGET_DIR/../ssl/link"
    export OPENSSL_INCLUDE_DIR="$CARGO_TARGET_DIR/../ssl/usr/include"
    export C_INCLUDE_PATH="$OPENSSL_INCLUDE_DIR/x86_64-linux-gnu"
fi
cargo build --workspace --exclude tv-lan --locked
"$CARGO_TARGET_DIR/debug/tv-service" &
service_pid=$!
trap 'kill "$service_pid" 2>/dev/null || true; wait "$service_pid" 2>/dev/null || true' EXIT
"$CARGO_TARGET_DIR/debug/tv-ui" "$@"
