#!/bin/bash
# The part of PC TV that belongs to root: its scripts in /opt/pctv, the packages
# they need and the settings of the system. image/install.sh runs it on a new
# system and image/update-system.sh after an update, so it can run again at any
# time. $1 is the version that these files belong to.
set -e
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
cd "$(dirname "$(readlink -f "$0")")"

# The session user may run some of these as root. So they and their folder are
# writable by root alone.
mkdir -p /opt/pctv
chown root:root /opt/pctv
chmod 755 /opt/pctv
for file in system.sh update-system.sh update-debian.sh install-chrome.sh session.sh ssh.sh open-partition.sh pctv terminal.py stopped.py packages.txt firmware.txt; do
    # A new system has them there already. A script that is running is replaced
    # by another file and not written over. That one is on the disk first, as a
    # power cut must not leave an empty session.sh.
    if [ "$PWD" != /opt/pctv ]; then
        install "$file" "/opt/pctv/$file.new"
        sync "/opt/pctv/$file.new"
        mv "/opt/pctv/$file.new" "/opt/pctv/$file"
    fi
    chown root:root "/opt/pctv/$file"
    chmod 755 "/opt/pctv/$file"
done
# The command for the developer terminal and SSH.
install -m 755 pctv /usr/local/bin/pctv

# Debian's servers, each where it is missing: the release, its security fixes and
# its other fixes, such as new time zones. Installed without network, a system
# has none, and with a network that failed halfway only some. The installer's
# entry for its own medium goes, as apt fails without the stick.
sources=/etc/apt/sources.list
touch "$sources"
# The last line may lack its end, and the next one must not continue it.
sed -i -e 's/^deb cdrom:/# &/' -e '$a\' "$sources"
# shellcheck source=/dev/null
suite=$(. /etc/os-release && echo "${VERSION_CODENAME:-trixie}")
archive() {
    # In the one-line format and in the one of the .sources files, where the
    # suites may go on in indented lines. apt reads no other files there.
    grep -Ehqs "^(deb[[:space:]].*(https?|ftp)://[^[:space:]]+|Suites:.*|([[:space:]][^#]*)?)[[:space:]]+$2([[:space:]]|\$)" \
        "$sources" /etc/apt/sources.list.d/*.list /etc/apt/sources.list.d/*.sources ||
        echo "deb $1 $2 main non-free-firmware" >> "$sources"
}
archive http://deb.debian.org/debian "$suite"
archive http://security.debian.org/debian-security "$suite-security"
archive http://deb.debian.org/debian "$suite-updates"

# Checks that every package is there. On a new system they are, installed
# without network. An update adds those that are missing and needs one.
# dpkg-query also succeeds for a package that another one only mentions, so the
# states are compared.
packages=$(grep -hv '^#' packages.txt firmware.txt)
# shellcheck disable=SC2086 # one argument per package
if dpkg-query -W -f '${db:Status-Status}\n' $packages 2>&1 | grep -qvx installed; then
    # apt refuses to install anything while an interrupted run is unfinished.
    DEBIAN_FRONTEND=noninteractive dpkg --force-confdef --force-confold --configure -a || true
    # A server that is not Debian's, such as Chrome's, does not hold back the
    # rest. Without Debian's the installation fails.
    apt-get update -qq || true
    DEBIAN_FRONTEND=noninteractive apt-get install -y -q -o DPkg::Lock::Timeout=120 $packages
fi

# What the session user may do as root without a password: download Chrome, bring
# this part to a published version, update Debian's packages, switch SSH and open
# a partition of the computer's own disks read only. That script checks by itself
# which one it is given. sudo ignores the file while its name has a dot.
cat > /etc/sudoers.d/pctv.new <<'X'
tv ALL=(root) NOPASSWD: /opt/pctv/install-chrome.sh "", /opt/pctv/update-system.sh, /opt/pctv/update-debian.sh check, /opt/pctv/update-debian.sh install, /opt/pctv/ssh.sh status, /opt/pctv/ssh.sh enable, /opt/pctv/ssh.sh disable, /opt/pctv/open-partition.sh
X
chmod 0440 /etc/sudoers.d/pctv.new
if visudo -cf /etc/sudoers.d/pctv.new; then
    mv /etc/sudoers.d/pctv.new /etc/sudoers.d/pctv
else
    rm -f /etc/sudoers.d/pctv.new
fi

# PC TV changes the time zone in its settings, without a password. It also
# mounts and turns off USB drives. udisks2 has other names for these actions on
# the computer's own disks and for drives that another user mounted, so those
# stay closed. It cannot tell a rule whether a disk would be mounted read only,
# so for these there is open-partition.sh.
mkdir -p /etc/polkit-1/rules.d
cat > /etc/polkit-1/rules.d/50-pctv.rules <<'X'
polkit.addRule(function(action, subject) {
    var allowed = [
        "org.freedesktop.timedate1.set-timezone",
        "org.freedesktop.udisks2.filesystem-mount",
        "org.freedesktop.udisks2.power-off-drive"
    ];
    if (allowed.indexOf(action.id) >= 0 && subject.user == "tv") {
        return polkit.Result.YES;
    }
});
X
chmod 644 /etc/polkit-1/rules.d/50-pctv.rules

mkdir -p /etc/systemd/system/getty@tty1.service.d
cat > /etc/systemd/system/getty@tty1.service.d/autologin.conf <<'X'
[Service]
ExecStart=
ExecStart=-/sbin/agetty --autologin tv --noclear %I $TERM
X

# The lid stays closed for good. Closing it neither sleeps nor locks the box,
# PC TV decides when to sleep. The power button keeps its default, an orderly
# shutdown, for when the menu does not run. A running menu takes it over, see
# crates/tv-ui/src/power_button.rs, so ignoring it here would leave no way out.
mkdir -p /etc/systemd/logind.conf.d
cat > /etc/systemd/logind.conf.d/pctv.conf <<'X'
[Login]
HandleLidSwitch=ignore
HandleLidSwitchExternalPower=ignore
HandleLidSwitchDocked=ignore
X
# The log of the last starts stays readable after the laptop turned itself off.
# Debian keeps it on the disk where /var/log/journal exists, up to 4 GB. It
# writes only every five minutes, and what came last would be missing.
mkdir -p /etc/systemd/journald.conf.d
cat > /etc/systemd/journald.conf.d/pctv.conf <<'X'
[Journal]
Storage=persistent
SystemMaxUse=200M
SyncIntervalSec=1min
X
# With the lid closed a USB mouse, keyboard or remote receiver has to wake the
# box. The kernel leaves wake off for most of them, so it is turned on for each
# USB device with a HID interface (class 3), and for no other. A device that
# cannot wake has no wakeup file and is left alone.
cat > /etc/udev/rules.d/90-pctv-wake.rules <<'X'
ACTION=="add", SUBSYSTEM=="usb", ENV{DEVTYPE}=="usb_interface", ENV{INTERFACE}=="3/*", RUN+="/bin/sh -c 'test ! -e /sys%p/../power/wakeup || echo enabled > /sys%p/../power/wakeup'"
X

# Keep tv-ui unprivileged. The fresh image owns its LAN port 80 mapping.
cat > /etc/pctv-phone.nft <<'NFT'
# On a dedicated PC TV image, only private LAN clients targeting this machine's
# private IPv4 address use port 80. The UI still enforces the interface subnet.
table ip pctv_phone {
    chain local_http {
        type nat hook prerouting priority dstnat; policy accept;
        ip saddr { 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16 } ip daddr { 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16 } fib daddr type local tcp dport 80 redirect to :18084
    }
}
NFT
grep -qF /etc/pctv-phone.nft /etc/nftables.conf || echo 'include "/etc/pctv-phone.nft"' >> /etc/nftables.conf
systemctl enable nftables.service

# Before 0.2.3 suspend was the only choice that worked, and the default. Standby
# takes its place once. Someone who wants suspend can set it again.
if dpkg --compare-versions "$(cat /opt/pctv/system-version 2>/dev/null || echo 0)" lt 0.2.3 &&
    [ -f /home/tv/pctv.env ]; then
    sed -i 's/^PC_TV_SLEEP=suspend$/PC_TV_SLEEP=standby/' /home/tv/pctv.env
fi
echo "$1" > /opt/pctv/system-version
