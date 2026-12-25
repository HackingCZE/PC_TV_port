#!/usr/bin/env bash
# Build target/pc-tv.iso: the Debian network installer plus PC TV and the
# answers that make it install into a system that boots straight into the menu.
# Needs xorriso and apt-ftparchive (sudo apt install xorriso apt-utils) and
# network access. The image it builds installs without network.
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
    # Debian keeps only the newest version there and moves the others away.
    file="$version/amd64/iso-cd/debian-$version-amd64-netinst.iso"
    wget -O "$base" "https://cdimage.debian.org/debian-cd/$file" ||
        wget -O "$base" "https://cdimage.debian.org/cdimage/archive/$file"
    echo "$sha256  $base" | sha256sum --check
fi

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/pctv/media"
cp "$CARGO_TARGET_DIR/release/tv-ui" "$CARGO_TARGET_DIR/release/tv-service" image/install.sh image/install-chrome.sh image/session.sh image/system.sh image/update-system.sh image/update-debian.sh image/packages.txt image/firmware.txt image/room.sh image/room.templates "$stage/pctv/"
cp -r crates/tv-ui/intro "$stage/pctv/"
cp image/ssh.sh image/open-partition.sh image/terminal.py image/stopped.py image/pctv "$stage/pctv/"
# The test bench's sample files for the Video and Photos apps.
if [[ $bench == 1 && -d target/test-media ]]; then
    cp -r target/test-media/. "$stage/pctv/media/"
fi
cp image/preseed.cfg "$stage/"

# The installer takes these from Debian's image. One that is not there would
# stop it near the end.
firmware=$(grep -v '^#' image/firmware.txt | xargs)
pool=$(xorriso -indev "$base" -find /pool -name '*.deb' 2>/dev/null)
for package in $firmware; do
    grep -q "/${package}_" <<< "$pool" || { echo "$package is not on Debian's image" >&2; exit 1; }
done
sed -i "s/FIRMWARE/$firmware/" "$stage/preseed.cfg"

# image/packages.txt with every dependency, as a package folder on the image, so
# that the installation needs no network. They are resolved against an empty
# system, so whatever the installed base system lacks or has older is there.
# Debian's signing key comes from Debian's own image.
# ponytail: downloads about 330 MB on every build, keep the archives in
# $cache if builds get frequent.
apt="$stage/apt"
mkdir -p "$apt/state/lists/partial" "$apt/cache/archives/partial" "$apt/none" "$stage/pctv/debs"
key=$(xorriso -indev "$base" -find /pool/main/d/debian-archive-keyring -name '*.deb' 2>/dev/null | tr -d "'")
xorriso -osirrox on -indev "$base" -extract "$key" "$apt/keyring.deb" 2>/dev/null
dpkg-deb -x "$apt/keyring.deb" "$apt/keyring"
signed="[signed-by=$apt/keyring/usr/share/keyrings/debian-archive-keyring.pgp]"
cat > "$apt/sources.list" <<X
deb $signed http://deb.debian.org/debian trixie main
deb $signed http://security.debian.org/debian-security trixie-security main
X
: > "$apt/status"
# Nothing of the build machine's own apt setup applies.
cat > "$apt/apt.conf" <<X
Dir::State "$apt/state"; Dir::State::status "$apt/status"; Dir::Cache "$apt/cache";
Dir::Etc::SourceList "$apt/sources.list"; Dir::Etc::SourceParts "$apt/none";
Dir::Etc::Parts "$apt/none"; Dir::Etc::Preferences "$apt/none"; Dir::Etc::PreferencesParts "$apt/none";
Dir::Etc::TrustedParts "$apt/none"; APT::Architecture "amd64"; APT::Architectures { "amd64"; };
Debug::NoLocking "true"; Acquire::Languages "none";
X
export APT_CONFIG="$apt/apt.conf"
apt-get -qq update
# shellcheck disable=SC2046 # one argument per package
apt-get -qq -y --download-only install $(grep -v '^#' image/packages.txt)
unset APT_CONFIG
mv "$apt"/cache/archives/*.deb "$stage/pctv/debs/"
(cd "$stage/pctv/debs" && apt-ftparchive packages . > Packages && apt-ftparchive release . > Release)

kernel="auto=true priority=critical file=/cdrom/preseed.cfg"
# The bench answers the language questions too, so that it runs unattended.
erase="locale=en_US.UTF-8 keymap=us time/zone=Europe/Prague partman-auto/disk=/dev/sda partman-auto/method=regular partman-auto/choose_recipe=atomic partman-partitioning/confirm_write_new_label=true partman/choose_partition=finish partman/confirm=true partman/confirm_nooverwrite=true"
cat > "$stage/isolinux.cfg" <<X
path
default vesamenu.c32
prompt 0
timeout 0
menu title PC TV installer
label install
    menu label ^Install PC TV
    menu default
    kernel /install.amd/vmlinuz
    append initrd=/install.amd/initrd.gz $kernel vga=788 --- quiet
X
cat > "$stage/grub.cfg" <<X
set timeout=-1
menuentry "Install PC TV" {
    linux /install.amd/vmlinuz $kernel --- quiet
    initrd /install.amd/initrd.gz
}
X
if [[ $bench == 1 ]]; then
    sed -i 's/^d-i pkgsel\/include string .*/& openssh-server/' "$stage/preseed.cfg"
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
