#!/bin/bash
# Runs once inside the freshly installed system. It makes the machine boot
# straight into PC TV: no boot menu, no login screen and no desktop.
set -e
cd /opt/pctv
chmod +x tv-ui tv-service session.sh install-chrome.sh

# PC TV's packages, see image/packages.txt, from the folder that scripts/build-iso.sh
# put on the image. apt reads only that folder here, so no network is needed.
echo 'deb [trusted=yes] file:/opt/pctv/debs ./' > debs/sources.list
mkdir -p debs/lists/partial debs/none
offline=(-o Dir::Etc::SourceList=/opt/pctv/debs/sources.list -o Dir::Etc::SourceParts=/opt/pctv/debs/none -o Dir::State::Lists=/opt/pctv/debs/lists)
apt-get "${offline[@]}" -qq update
# shellcheck disable=SC2046 # one argument per package
DEBIAN_FRONTEND=noninteractive apt-get "${offline[@]}" -y -q install $(grep -v '^#' packages.txt)
rm -rf debs
# Installed without network, apt has no Debian mirror. Chrome's dependencies
# and later updates need one.
grep -Eqs '^deb (http|ftp)' /etc/apt/sources.list || cat >> /etc/apt/sources.list <<'X'
deb http://deb.debian.org/debian trixie main non-free-firmware
deb http://security.debian.org/debian-security trixie-security main non-free-firmware
X

# Chrome is not in Debian. A failed download leaves the rest of the system usable.
./install-chrome.sh || true
# The session user may run that one script as root, so that PC TV can offer the
# download later. Nothing else is allowed. Keep the script and its folder
# writable by root alone. sudo ignores the file while its name has a dot.
chown root:root . install-chrome.sh
chmod 755 . install-chrome.sh
echo 'tv ALL=(root) NOPASSWD: /opt/pctv/install-chrome.sh' > /etc/sudoers.d/pctv.new
chmod 0440 /etc/sudoers.d/pctv.new
if visudo -cf /etc/sudoers.d/pctv.new; then
    mv /etc/sudoers.d/pctv.new /etc/sudoers.d/pctv
else
    rm -f /etc/sudoers.d/pctv.new
fi

# With another system on the disk the boot menu shows both for five seconds,
# PC TV first. Alone, PC TV starts without a menu. The installer has already
# turned os-prober on in GRUB when it found one.
others=$(os-prober 2>/dev/null || true)
timeout=0
[ -z "$others" ] || timeout=5
# Windows keeps the hardware clock in local time, so PC TV does too. The
# installer sets the clock before it can see Windows and stays at UTC.
if echo "$others" | grep -q ':Windows:'; then
    printf '0.0 0 0.0\n0\nLOCAL\n' > /etc/adjtime
fi
sed -i "s/^GRUB_TIMEOUT=.*/GRUB_TIMEOUT=$timeout/; s/^GRUB_CMDLINE_LINUX_DEFAULT=.*/GRUB_CMDLINE_LINUX_DEFAULT=\"quiet loglevel=3\"/" /etc/default/grub
update-grub

mkdir -p /etc/systemd/system/getty@tty1.service.d
cat > /etc/systemd/system/getty@tty1.service.d/autologin.conf <<'X'
[Service]
ExecStart=
ExecStart=-/sbin/agetty --autologin tv --noclear %I $TERM
X

# The lid stays closed for good. Closing it neither sleeps nor locks the box,
# PC TV decides when to sleep.
mkdir -p /etc/systemd/logind.conf.d
cat > /etc/systemd/logind.conf.d/pctv.conf <<'X'
[Login]
HandleLidSwitch=ignore
HandleLidSwitchExternalPower=ignore
HandleLidSwitchDocked=ignore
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
echo 'include "/etc/pctv-phone.nft"' >> /etc/nftables.conf
systemctl enable nftables.service

home=/home/tv
mkdir -p "$home/.config/openbox" "$home/Videos" "$home/Pictures"
cp -rn media/Videos/. "$home/Videos/" 2>/dev/null || true
cp -rn media/Pictures/. "$home/Pictures/" 2>/dev/null || true
# Test switches, read at every start.
cat > "$home/pctv.env" <<'X'
# Screen size, such as 1920x1080. Empty lets PC TV choose: the screen's best
# mode up to Full HD, or the one chosen in Settings.
RES=
# Empty picks the renderer automatically. Or: winit-software, winit-femtovg
SLINT_BACKEND=
# 1 shows redraws per second in the corner, 0 leaves it to Settings → Power.
PC_TV_FPS=0
# HTTP only on a trusted LAN. Set 0 for HTTPS on port 8443.
PC_TV_LAN_HTTP=1
# Sleep: suspend wakes in seconds on a click or key. Or hibernate, which keeps
# the session through a power cut but needs swap of at least the RAM.
PC_TV_SLEEP=suspend
# Extra Chrome switches, for example "--disable-gpu".
PC_TV_CHROME_FLAGS=""
X
cat > "$home/.config/openbox/rc.xml" <<'X'
<?xml version="1.0" encoding="UTF-8"?>
<openbox_config xmlns="http://openbox.org/3.4/rc">
  <applications>
    <application class="*" type="normal"><decor>no</decor><fullscreen>yes</fullscreen></application>
  </applications>
</openbox_config>
X
echo 'exec /opt/pctv/session.sh' > "$home/.xinitrc"
# Only the first console starts the TV session, so SSH logins stay plain shells.
echo '[ -z "$DISPLAY" ] && [ "$(tty)" = /dev/tty1 ] && exec startx >/dev/null 2>&1' > "$home/.bash_profile"
chown -R tv:tv "$home"
