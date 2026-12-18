#!/usr/bin/env bash
# Build target/pc-tv.iso: the Debian network installer plus PC TV and the
# answers that make it install into a system that boots straight into the menu.
# Needs xorriso (sudo apt install xorriso) and network access.
# PC_TV_BENCH=1 builds the test bench's image: it adds an SSH server, the
# sample files of target/test-media and the "Automatic install" entry, which
# erases the first disk without asking. A public image has none of them.
set -euo pipefail
bench=${PC_TV_BENCH:-0}
cd "$(dirname "$0")/.."
if ! command -v cargo >/dev/null && [[ -f "$HOME/.cargo/env" ]]; then
    source "$HOME/.cargo/env"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/pc-tv-port/target}"
version=13.8.0
sha256=3770c7a54890f7574a68a8b402e553806a81d6bccfb379554caad3a9a857931e
cache="$HOME/.cache/pc-tv-port/iso"
base="$cache/debian-$version-amd64-netinst.iso"
mkdir -p "$cache" target

cargo build --release --workspace --locked
if ! echo "$sha256  $base" | sha256sum --check --status 2>/dev/null; then
    wget -O "$base" "https://cdimage.debian.org/debian-cd/$version/amd64/iso-cd/debian-$version-amd64-netinst.iso"
    echo "$sha256  $base" | sha256sum --check
fi

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/pctv/media"
cp "$CARGO_TARGET_DIR/release/tv-ui" "$CARGO_TARGET_DIR/release/tv-service" image/install.sh image/install-chrome.sh image/session.sh "$stage/pctv/"
cp -r crates/tv-ui/intro "$stage/pctv/"
# The test bench's sample files for the Video and Photos apps.
if [[ $bench == 1 && -d target/test-media ]]; then
    cp -r target/test-media/. "$stage/pctv/media/"
fi
cp image/preseed.cfg "$stage/"

kernel="auto=true priority=critical locale=en_US.UTF-8 keymap=us file=/cdrom/preseed.cfg"
erase="partman-auto/disk=/dev/sda partman/confirm=true partman/confirm_nooverwrite=true"
cat > "$stage/isolinux.cfg" <<X
path
default vesamenu.c32
prompt 0
timeout 0
menu title PC TV installer
label install
    menu label ^Install PC TV (asks which disk to erase)
    menu default
    kernel /install.amd/vmlinuz
    append initrd=/install.amd/initrd.gz $kernel vga=788 --- quiet
X
cat > "$stage/grub.cfg" <<X
set timeout=-1
menuentry "Install PC TV (asks which disk to erase)" {
    linux /install.amd/vmlinuz $kernel --- quiet
    initrd /install.amd/initrd.gz
}
X
if [[ $bench == 1 ]]; then
    sed -i 's/^tasksel tasksel\/first multiselect standard$/&, ssh-server/' "$stage/preseed.cfg"
    # VirtualBox's driver prefers 800x600. The bench stays at 1920x1080, so
    # that its measurements compare.
    sed -i 's/^RES=$/RES=1920x1080/' "$stage/pctv/install.sh"
    grep -qx RES=1920x1080 "$stage/pctv/install.sh" || { echo "install.sh has no RES= line" >&2; exit 1; }
    cat >> "$stage/isolinux.cfg" <<X
label auto
    menu label ^Automatic install (ERASES the first disk without asking)
    kernel /install.amd/vmlinuz
    append initrd=/install.amd/initrd.gz $kernel $erase vga=788 --- quiet
X
    cat >> "$stage/grub.cfg" <<X
menuentry "Automatic install (ERASES the first disk without asking)" {
    linux /install.amd/vmlinuz $kernel $erase --- quiet
    initrd /install.amd/initrd.gz
}
X
fi
rm -f target/pc-tv.iso
xorriso -indev "$base" -outdev target/pc-tv.iso -boot_image any replay \
    -map "$stage/pctv" /pctv -map "$stage/preseed.cfg" /preseed.cfg \
    -map "$stage/isolinux.cfg" /isolinux/isolinux.cfg -map "$stage/grub.cfg" /boot/grub/grub.cfg
ls -lh target/pc-tv.iso
