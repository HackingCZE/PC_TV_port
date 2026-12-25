#!/bin/bash
# Updates Debian's packages and Google Chrome for Settings → Updates, which runs
# it as root through /etc/sudoers.d/pctv. The user chooses nothing but the step:
# "check" reads the package lists and prints how many packages have an update
# and the bytes to download. "install" installs them and prints the percentage,
# a number on each line.
# Ends with 3 when another program installs something, 4 when nothing could be
# downloaded and 5 when the disk is too full. The log has what apt said.
set -u
export PATH=/usr/sbin:/usr/bin:/sbin:/bin LC_ALL=C DEBIAN_FRONTEND=noninteractive
log=/var/log/pctv-debian.log
boot=/boot
step=${1:-}
[[ $# == 1 && "$step" =~ ^(check|install)$ ]] || {
    echo 'Usage: update-debian.sh check|install' >&2
    exit 2
}
# The TV session may end or crash meanwhile, and dpkg must not stop halfway. So
# this gets a session of its own, and no signal or closed pipe of the menu ends
# it. A menu that starts anew may ask again before it is done. The lock keeps
# that run away from this one's log, and no program started here inherits it.
if [[ -z "${PCTV_APART:-}" ]]; then
    PCTV_APART=1 exec setsid --fork --wait flock --nonblock --close --conflict-exit-code 3 "$log" "$0" "$step"
fi
trap '' HUP INT TERM PIPE
cd /
exec < /dev/null
: > "$log"

# What the last command of `run` wrote.
start=0
said() { tail -c "+$((start + 1))" "$log"; }
says() { grep -Eqi "$1" <(said); }

why() {
    if says 'no space left|enough free space'; then
        echo 5
    elif says '^(E|W): .*(https?://|Unable to fetch)'; then
        echo 4
    else
        echo 1
    fi
}
fail() {
    echo "Debian's packages: $step ended with $1, see $log" >&2
    exit "$1"
}

# Another apt can be at work, such as the one that installs Chrome. It has two
# minutes to finish.
run() {
    local tries=24 code
    while :; do
        start=$(stat -c %s "$log")
        "$@" >> "$log" 2>&1 && return
        code=$?
        says 'could not get lock|unable to lock|lock was locked' || return "$code"
        ((tries -= 1)) || fail 3
        sleep 5
    done
}

# `upgrade` never removes a package, and it brings the new ones that updates
# need, such as the next kernel. Not full-upgrade, which may remove some.
# Configuration files that were changed here stay as they are.
apt=(apt-get -y -o Acquire::Retries=2 -o Acquire::http::Timeout=30 -o Acquire::https::Timeout=30
    -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold)
upgrade=(--fix-broken --with-new-pkgs --no-remove upgrade)

# Sets the packages to install, the ones that an interrupted run left
# unfinished, and the bytes to download.
plan() {
    run "${apt[@]}" --simulate "${upgrade[@]}" || fail "$(why)"
    packages=$(said | awk '$1 == "Inst" { print $2 }')
    unfinished=$(dpkg-query -W -f '${db:Status-Status} ${Package}\n' | awk '/^(unpacked|half-|triggers-)/ { print $2 }')
    run "${apt[@]}" -qq --print-uris "${upgrade[@]}" || fail "$(why)"
    bytes=$(said | awk '/^\047/ { sum += $3 } END { printf "%.0f", sum }')
}

# KiB free where the folder is.
room() { df -Pk "$1" | awk 'NR == 2 { print $4 }'; }

# Unpacked packages need more than their download. In /boot each kernel has its
# initrd, which is written anew beside the old one.
enough_room() {
    local need=$((bytes * 3 / 1024 + 500 * 1024)) folder initrd
    for folder in /usr /var; do
        (($(room "$folder") >= need)) || return
    done
    initrd=$(stat -c %s "$boot"/initrd.img-* 2>/dev/null | sort -n | tail -n 1)
    need=$((${initrd:-0} / 1024))
    if grep -q '^linux-image-[0-9]' <<< "$packages"; then need=$((need * 2 + 60 * 1024)); fi
    (($(room "$boot") >= need))
}

# Passes on apt's progress as half of the whole, which begins at $1.
half() {
    local kind a b percent last=
    while IFS=: read -r kind _ a b _; do
        [[ $kind == dlstatus || $kind == pmstatus ]] || continue
        # The name of a package can bring a colon of its own.
        [[ $a =~ ^[0-9] ]] || a=$b
        [[ ${a%%.*} =~ ^[0-9]{1,3}$ ]] || continue
        percent=$(($1 + 10#${a%%.*} / 2))
        [[ $percent == "$last" ]] || echo "$percent"
        last=$percent
    done 2>/dev/null
}

if [[ $step == check ]]; then
    run "${apt[@]}" update
    code=$?
    # A server that is not Debian's, such as the one of Chrome, does not hold
    # back the rest.
    failed='^(E:|W: Failed to fetch) .*https?://'
    if says "$failed.*debian" || { [[ $code != 0 ]] && ! says "$failed"; }; then
        fail "$(why)"
    fi
    says "$failed" && partly=1
    plan
    count=$(sort -u <<< "$packages"$'\n'"$unfinished" | grep -c .)
    # Without all of the servers nobody knows whether everything is current.
    [[ $count != 0 || -z ${partly:-} ]] || fail 4
    echo "$count $bytes"
    exit
fi

# A power cut may have interrupted the last run. What this cannot repair, apt
# does with the packages it needs.
run dpkg --force-confdef --force-confold --configure -a
# Kernels that apt itself needs no longer, never the one that runs. They would
# fill /boot in time. Without this file apt spares none, not even the newest.
if [[ -s /etc/apt/apt.conf.d/01autoremove ]] && run "${apt[@]}" --simulate autoremove; then
    kernels=$(said | awk '$1 == "Remv" && $2 ~ /^linux-image-[0-9]/ { print $2 }')
    # shellcheck disable=SC2086 # one argument per package
    [[ -z $kernels || $kernels == *"linux-image-$(uname -r)"* ]] || run "${apt[@]}" remove $kernels
fi
plan
enough_room || fail 5
# Everything is on the disk before anything is installed, so a network that
# fails leaves the system as it was.
run "${apt[@]}" -o APT::Status-Fd=3 --download-only "${upgrade[@]}" 3> >(half 0) || fail "$(why)"
if ! run "${apt[@]}" -o APT::Status-Fd=3 --no-download "${upgrade[@]}" 3> >(half 50); then
    code=$(why)
    run dpkg --force-confdef --force-confold --configure -a
    fail "$code"
fi
# Everything is installed, whatever becomes of this.
apt-get clean >> "$log" 2>&1
exit 0
