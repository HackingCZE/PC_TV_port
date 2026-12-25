#!/usr/bin/env bash
# Play a TV toward PC TV over HDMI-CEC without a TV. The kernel's vivid driver
# emulates an HDMI input, which acts as the TV, wired to an HDMI output, which
# stands for this PC. The script plays the TV's side with cec-ctl.
#
# Run inside the test machine: bash cec-vivid.sh [--self-test]
# Without --self-test, PC TV must be running and own the output's adapter.
# --self-test registers that adapter as "PC TV" itself and checks only what
# the kernel does, so it passes without PC TV.
# Needs cec-ctl from v4l-utils, and sudo to load vivid.
set -euo pipefail

self_test=0
[[ ${1:-} == --self-test ]] && self_test=1
log=~/tv-ui.log
work=$(mktemp -d)
trap 'jobs -p | xargs -r kill; rm -rf "$work"' EXIT

pass() { echo "ok   $*"; }
fail() {
    echo "FAIL $*" >&2
    exit 1
}
# within <seconds> <command...>: retry the command until it succeeds.
within() {
    local end=$((SECONDS + $1))
    shift
    until "$@"; do
        ((SECONDS < end)) || return 1
        sleep 0.2
    done
}
# adapter <name>: the /dev/cecN of the CEC adapter with this name.
adapter() { cec-ctl -A | awk -v name="($1):" '$NF == name { getline; print $1 }'; }

command -v cec-ctl >/dev/null || fail "cec-ctl is missing: sudo apt install v4l-utils"
# One HDMI input (the TV) and one HDMI output (this PC). udev gives the new
# devices to the video group a moment after they appear.
if ! grep -q '^vivid ' /proc/modules; then
    sudo modprobe vivid num_inputs=1 input_types=0x3 num_outputs=1 output_types=0x1
    udevadm settle
fi
tv_dev=$(adapter vivid-000-vid-cap0) pc_dev=$(adapter vivid-000-vid-out0)
[[ -n $tv_dev && -n $pc_dev ]] || fail "vivid has no HDMI input and output: sudo rmmod vivid, then run again"
tv=(-s -d "$tv_dev") pc=(-s -d "$pc_dev")
pass "vivid: TV on $tv_dev, PC on $pc_dev"

# The output gets its physical address from the input's EDID once the two
# are connected.
for node in /sys/class/video4linux/video*; do
    [[ $(<"$node/name") == vivid-000-vid-cap ]] && capture=/dev/${node##*/}
done
v4l2-ctl -d "$capture" --set-ctrl hdmi_000_0_is_connected_to=2
pc_address() { pa=$(cec-ctl "${pc[@]}" -x) && [[ $pa != f.f.f.f ]]; }
within 5 pc_address || fail "the PC side got no physical address"
pass "HDMI connected, PC physical address $pa"

cec-ctl "${tv[@]}" --tv >/dev/null
pass "TV registered at logical address $(cec-ctl "${tv[@]}" -l)"

if ((self_test)); then
    trap 'cec-ctl "${pc[@]}" --clear >/dev/null; jobs -p | xargs -r kill; rm -rf "$work"' EXIT
    # Without --no-rc-passthrough the kernel would also type the keys into
    # the running session through the adapter's input device.
    cec-ctl "${pc[@]}" --playback -o "PC TV" --no-rc-passthrough >/dev/null
fi
pc_registered() { la=$(cec-ctl "${pc[@]}" -l) && [[ -n $la ]]; }
within 5 pc_registered || fail "PC TV did not register as a playback device on $pc_dev within 5 s"
pass "PC TV registered at logical address $la"

# ask <reply pattern> <what> <message...>: the TV sends a message to PC TV,
# and the reply must match. cec-ctl waits one second for a reply, as a TV may.
ask() {
    local want=$1 what=$2 out
    shift 2
    out=$(timeout 5 cec-ctl "${tv[@]}" -t "$la" "$@" 2>&1) || true
    grep -q -- "$want" <<<"$out" || fail "$what: $(tail -1 <<<"$out" | xargs)"
    pass "$what"
}
# The kernel answers these from what PC TV registered.
ask "phys-addr: $pa" "physical address $pa" --give-physical-addr
ask "name: PC TV" "OSD name PC TV" --give-osd-name
ask "cec-version:" "CEC version" --get-cec-version

if ((self_test)); then
    # What the PC side receives, in place of PC TV.
    stdbuf -oL cec-ctl "${pc[@]}" -W >"$work/pc" 2>&1 &
else
    # What the TV receives, for the broadcasts PC TV must send.
    stdbuf -oL cec-ctl "${tv[@]}" -W >"$work/tv" 2>&1 &
    sleep 0.5
    active_source() { grep -A1 'ACTIVE_SOURCE (0x82)' "$work/tv" | grep -q "phys-addr: $pa"; }
    cec-ctl "${tv[@]}" -t 15 --set-stream-path phys-addr="$pa" >/dev/null
    within 5 active_source || fail "PC TV did not answer Set Stream Path with Active Source $pa"
    pass "Set Stream Path, PC TV is the active source"
    ask "MENU_STATUS" "Menu Request answered with Menu Status" --menu-request menu-req=query
    ask "pwr-state: on" "power status on" --give-device-power-status
fi
sleep 0.5

# logged <key>: PC TV wrote the key to its log since the key was sent.
logged() { grep -q "cec: key $1\$" <(tail -n +$((before + 1)) "$log"); }
# key <cec-ctl name> <key PC TV logs, empty for the TV's own keys>: press and
# release a remote key, then look for it on the PC side.
key() {
    before=0
    [[ -f $log ]] && before=$(wc -l <"$log")
    timeout 5 cec-ctl "${tv[@]}" -t "$la" --user-control-pressed ui-cmd="$1" >/dev/null
    timeout 5 cec-ctl "${tv[@]}" -t "$la" --user-control-released >/dev/null
    if ((self_test)); then
        within 5 grep -q "ui-cmd: $1 (" "$work/pc" || fail "key $1 did not reach the PC side"
        pass "key $1 reached the PC side"
    elif [[ ! -f $log ]]; then
        pass "key $1 sent, no $log to check"
    elif [[ -z $2 ]]; then
        # The TV keeps the volume, PC TV must not act on it.
        sleep 1
        ! logged '.*' || fail "PC TV took $1, which is the TV's"
        pass "key $1 left to the TV"
    else
        within 5 logged "$2" || fail "PC TV did not log 'cec: key $2' for $1 in $log"
        pass "key $1 logged by PC TV as $2"
    fi
}
# The remote's key and the menu key PC TV turns it into.
for pair in up:UpArrow down:DownArrow left:LeftArrow right:RightArrow select:Return \
    device-root-menu:Home back:Escape play:Space pause:Space volume-up:; do
    key "${pair%%:*}" "${pair#*:}"
done
echo "All checks passed."
