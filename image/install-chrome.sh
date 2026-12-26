#!/bin/bash
# Downloads and installs Google Chrome, which is not in Debian. install.sh runs
# it during installation, and PC TV runs it later through the one sudo rule in
# /etc/sudoers.d/pctv when Chrome is missing. It runs as root on behalf of an
# unprivileged user, so it takes no arguments and reads no environment.
set -eo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin

# PC TV starts Chrome with a switch that Chrome warns about in a bar on every
# start. The switch only stops Chrome from telling pages that a program drives
# it, see run in crates/tv-ui/src/chrome.rs. This policy hides the bar.
mkdir -p /etc/opt/chrome/policies/managed
echo '{"CommandLineFlagSecurityWarningsEnabled": false}' > /etc/opt/chrome/policies/managed/pctv.json

# A private folder, because a fixed name in /tmp could be prepared by the user.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Only the percentage goes out, a number on each line, which PC TV shows.
wget --progress=dot:mega --tries=2 --timeout=30 -O "$work/chrome.deb" https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb 2>&1 |
    sed -un 's/.* \([0-9]\{1,3\}\)%.*/\1/p'
# Months after installation the package lists no longer match the mirror.
apt-get update -qq || true
# apt refuses to install anything while an interrupted run is unfinished.
DEBIAN_FRONTEND=noninteractive dpkg --force-confdef --force-confold --configure -a > /dev/null || true
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq -o DPkg::Lock::Timeout=60 "$work/chrome.deb"
