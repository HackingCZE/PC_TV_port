#!/bin/bash
# Opens a partition of the computer's own disks for Files, read only. $1 is its
# name, such as sda3. The session user may run this as root without a password,
# so this script and not the caller decides what is opened, and how.
set -uo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin LC_ALL=C
refuse() {
    echo "open-partition.sh: $1" >&2
    exit 2
}
name=${1:-}
[[ $# == 1 && "$name" =~ ^[a-z0-9]+$ ]] || refuse 'Usage: open-partition.sh sda3'
device="/dev/$name"
folder="/run/pctv/$name"
mountpoint -q "$folder" && exit

# The same rules as in `partitions` in crates/tv-ui/src/media/usb.rs.
[[ $(lsblk -dnro TYPE "$device") == part ]] || refuse "$name is not a partition"
[[ $(lsblk -nrso TRAN "$device") != *usb* ]] || refuse "$name is on a USB drive"
# Also as swap, or through encryption or LVM.
[[ -z $(lsblk -nro MOUNTPOINTS "$device") ]] || refuse "$name is in use"
case $(lsblk -dnro PARTTYPE "$device") in
    # EFI, reserved by Microsoft, Windows recovery, swap and the root of a Linux
    # system, then EFI and Windows recovery on a disk with an MBR.
    c12a7328-f81f-11d2-ba4b-00a0c93ec93b | e3c9e316-0b5c-4db8-817d-f92df00215ae | \
    de94bba4-06d1-4d40-a16a-bfd50179d6ac | 0657fd6d-a4ab-43c4-84e5-0933c84b4f4f | \
    4f68bce3-e8cd-4db1-96e7-fbcaf984b709 | 0xef | 0x27) refuse "$name belongs to a system" ;;
esac
# "ro" alone is not enough. ext4 and Btrfs would still write what their journal
# has left. ntfs3 leaves the journal of Windows alone when it mounts read only.
case $(lsblk -dnro FSTYPE "$device") in
    ntfs) kind=ntfs3 options= ;;
    exfat) kind=exfat options= ;;
    vfat) kind=vfat options=,utf8=1 ;;
    ext[234]) kind=ext4 options=,noload ;;
    btrfs) kind=btrfs options=,rescue=nologreplay ;;
    *) refuse "$name has no file system that can be opened" ;;
esac

# The kernel then refuses to mount it for writing until the next start, and ext4
# does not tidy up deleted files, which it would do in spite of "ro".
blockdev --setro "$device" || exit 3
mkdir -p "$folder" || exit 3
mount -t "$kind" -o "ro,nosuid,nodev,noexec$options" "$device" "$folder"
