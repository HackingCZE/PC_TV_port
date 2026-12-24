#!/bin/sh
# The whole graphical session: a window manager that keeps PC TV fullscreen,
# the background service and the menu. Leaving the menu restarts the session,
# a crash only the menu.
. "$HOME/pctv.env"
[ -n "$SLINT_BACKEND" ] && export SLINT_BACKEND
# The menu sets the screen mode itself unless RES chooses one below.
export PC_TV_FPS PC_TV_CHROME_FLAGS PC_TV_LAN_HTTP PC_TV_SLEEP RES
# The menu covers the whole screen and never leaves that state.
export PC_TV_FULLSCREEN=1
output=$(xrandr | awk '/ connected/ { print $1; exit }')
if [ -n "$RES" ] && ! xrandr --output "$output" --mode "$RES" 2>/dev/null; then
    # shellcheck disable=SC2046 # the modeline is a list of separate numbers
    xrandr --newmode pctv $(cvt "${RES%x*}" "${RES#*x}" | sed -n 2p | cut -d' ' -f3-)
    xrandr --addmode "$output" pctv
    xrandr --output "$output" --mode pctv
fi
xset s off -dpms
openbox &
# Read Chrome from disk while the menu is idle. Its first start after boot
# measured 17.8 s without this and 1.7 s with it.
(nice ionice -c3 cat /opt/google/chrome/chrome /opt/google/chrome/*.pak /opt/google/chrome/*.so* /opt/google/chrome/*.dat /opt/google/chrome/*.bin > /dev/null 2>&1 &)
log=$HOME/tv-ui.log
: > "$log"
service=
crashes=0
trap '[ -z "$service" ] || kill "$service" 2>/dev/null' EXIT
trap 'exit 1' HUP INT TERM

# The version installed last, or else the one of the installation.
choose() {
    bin=/opt/pctv
    current=$(readlink -f "${XDG_DATA_HOME:-$HOME/.local/share}/pc-tv-port/current")
    if [ -x "$current/tv-service" ] && [ -x "$current/tv-ui" ]; then bin=$current; fi
}

# One service serves the whole session, however often the menu starts.
start_service() {
    kill -0 "$service" 2>/dev/null && return
    "$bin/tv-service" &
    service=$!
}

# Runs the menu again after a crash. Five crashes, each within ten minutes of
# its start, end that, so that a menu that cannot run does not flash for ever.
# These restarts stay within one boot, so display.rs, which gives up a screen
# mode after three quick boots, does not count them.
run_menu() {
    while :; do
        # Two updates in one session remove the version that it started with.
        # The new one brings its own service.
        if [ ! -x "$bin/tv-ui" ]; then
            kill "$service" 2>/dev/null
            wait "$service"
            choose
        fi
        start_service
        read -r started _ < /proc/uptime
        "$bin/tv-ui" >> "$log" 2>&1
        code=$?
        [ "$code" -ne 0 ] || exit 0
        read -r ended _ < /proc/uptime
        [ $((${ended%.*} - ${started%.*})) -lt 600 ] || crashes=0
        crashes=$((crashes + 1))
        echo "PC TV stopped with code $code, $crashes in a row" >> "$log"
        # Back to the menu without the logo video.
        export PC_TV_INTRO=0
        if [ "$crashes" -ge 5 ]; then
            # It waits for the user. Should it fail as well, the menu gets
            # another try once a minute, so the TV is never lost for good.
            /usr/bin/python3 /opt/pctv/stopped.py >> "$log" 2>&1 || sleep 60
            crashes=0
        else
            sleep "$crashes"
        fi
    done
}

choose
start_service
# The last line starts the menu, scripts/bench-vm.sh leaves it out.
run_menu
