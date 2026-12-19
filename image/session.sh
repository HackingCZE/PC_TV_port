#!/bin/sh
# The whole graphical session: a window manager that keeps PC TV fullscreen,
# the background service and the menu. Leaving the menu restarts the session.
. "$HOME/pctv.env"
[ -n "$SLINT_BACKEND" ] && export SLINT_BACKEND
export PC_TV_FPS PC_TV_CHROME_FLAGS PC_TV_LAN_HTTP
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
bin=/opt/pctv
current=$(readlink -f "${XDG_DATA_HOME:-$HOME/.local/share}/pc-tv-port/current")
if [ -x "$current/tv-service" ] && [ -x "$current/tv-ui" ]; then bin=$current; fi
# Keep the session cookies in the service across X and menu restarts. One that
# runs another build's program is stopped first, so that an update reaches it.
pid=$(systemctl --user show -P MainPID pc-tv-service.service 2>/dev/null)
if [ "$(readlink "/proc/$pid/exe")" != "$bin/tv-service" ]; then
    systemctl --user stop pc-tv-service.service 2>/dev/null
fi
# Older images without a user manager can still start a local service.
if ! systemctl --user is-active --quiet pc-tv-service.service &&
   ! systemd-run --user --collect --unit=pc-tv-service \
       --setenv=DISPLAY="$DISPLAY" --setenv=XAUTHORITY="${XAUTHORITY:-$HOME/.Xauthority}" "$bin/tv-service"; then
    "$bin/tv-service" &
fi
exec "$bin/tv-ui" > "$HOME/tv-ui.log" 2>&1
