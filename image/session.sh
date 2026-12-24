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
# systemd starts the portal, which shows the file dialogs of apps from Flathub.
# It has to know the screen.
systemctl --user import-environment DISPLAY XAUTHORITY 2>/dev/null
# Read Chrome from disk while the menu is idle. Its first start after boot
# measured 17.8 s without this and 1.7 s with it.
(nice ionice -c3 cat /opt/google/chrome/chrome /opt/google/chrome/*.pak /opt/google/chrome/*.so* /opt/google/chrome/*.dat /opt/google/chrome/*.bin > /dev/null 2>&1 &)
log=$HOME/tv-ui.log
: > "$log"
service=
crashes=0
trap '[ -z "$service" ] || kill "$service" 2>/dev/null' EXIT
trap 'exit 1' HUP INT TERM

# A version that was just installed is on trial. scripts/update.sh names it in
# this file, with its starts so far and the version before it. The menu removes
# the file after half a minute, see crates/tv-ui/src/updates.rs, so only starts
# that ended or hung before that count. After three of them the version before
# comes back, and as it is not on trial, this happens once.
# The count is written over the old one, which works on a full disk, and reaches
# the disk before a version that freezes the computer starts.
choose() {
    bin=/opt/pctv
    base="${XDG_DATA_HOME:-$HOME/.local/share}/pc-tv-port"
    current=$(readlink -f "$base/current")
    if [ -f "$base/trial" ] && read -r release starts previous < "$base/trial" && [ "$release" = "${current##*/}" ]; then
        case $starts in
        [0-2]) echo "$release $((starts + 1)) $previous" 1<> "$base/trial" && sync "$base/trial" ;;
        3)
            # The menu says so and does not offer this version by itself again.
            echo "$release" > "$base/failed"
            if [ -n "$previous" ] && [ -x "$base/releases/$previous/tv-ui" ]; then
                # It runs now even if the disk takes no new link. The trial stays
                # then, and the next start tries again.
                current="$base/releases/$previous"
                ln -sfn "$current" "$base/current.new" && mv -Tf "$base/current.new" "$base/current" && rm -f "$base/trial"
            elif [ -x "$bin/tv-ui" ]; then
                # The version of the installation, which has no link.
                current=
                rm -f "$base/current" && rm -f "$base/trial"
            else
                rm -f "$base/failed" "$base/trial"
            fi
            ;;
        esac
    fi
    if [ -x "$current/tv-service" ] && [ -x "$current/tv-ui" ]; then bin=$current; fi
}

# Whether the version that runs is the one on trial, and not one that waits for
# a restart.
on_trial() {
    [ -f "$base/trial" ] && read -r release _ < "$base/trial" && [ "$release" = "${bin##*/}" ]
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
        start_service
        read -r started _ < /proc/uptime
        "$bin/tv-ui" >> "$log" 2>&1
        code=$?
        [ "$code" -ne 0 ] || exit 0
        read -r ended _ < /proc/uptime
        [ $((${ended%.*} - ${started%.*})) -lt 600 ] || crashes=0
        crashes=$((crashes + 1))
        echo "PC TV stopped with code $code, $crashes in a row" >> "$log"
        # A version on trial has its next start counted and may give way to the
        # one before. Two updates in one session remove the one it started with.
        # Either brings its own service. An update that only waits for its
        # restart stays out of this session.
        if [ ! -x "$bin/tv-ui" ] || on_trial; then
            was=$bin
            choose
            if [ "$bin" != "$was" ]; then
                kill "$service" 2>/dev/null
                wait "$service"
                crashes=0
            fi
        fi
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
