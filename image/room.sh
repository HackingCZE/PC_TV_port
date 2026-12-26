#!/bin/sh
# Runs in the Debian installer right before partitioning, as partman's
# early_command. When no disk has room for PC TV next to what is on it, this
# says so and explains how to make room. The installer's own message for that
# case only says that partitioning failed. It never changes a disk.

# 16 GB in the 512-byte sectors that sysfs counts.
need=31250000
# The installer's own USB stick is a disk too.
medium=$(grep ' /cdrom ' /proc/mounts | cut -d' ' -f1)
disks=0
for disk in /sys/block/*; do
    name=${disk##*/}
    [ -f "$disk/size" ] || continue
    case $name in loop* | ram* | sr* | fd* | zram* | dm-* | md*) continue ;; esac
    case $medium in "/dev/$name"*) continue ;; esac
    disks=$((disks + 1))
    # The largest gap between the partitions, sorted by their first sector.
    # The first MiB and the end of the disk hold the partition table.
    end=2048 largest=0
    for part in $(for p in "$disk/$name"*/start; do
        [ -f "$p" ] && echo "$(cat "$p"):$(cat "${p%start}size")"
    done | sort -n); do
        start=${part%:*} size=${part#*:}
        [ $((start - end)) -gt $largest ] && largest=$((start - end))
        [ $((start + size)) -gt $end ] && end=$((start + size))
    done
    left=$(($(cat "$disk/size") - 34 - end))
    [ $left -gt $largest ] && largest=$left
    [ $largest -ge $need ] && exit 0
done
# No disk at all is the installer's own error.
[ $disks -gt 0 ] || exit 0

. /usr/share/debconf/confmodule
debconf-loadtemplate pctv /cdrom/pctv/room.templates
db_fset pctv/room seen false
db_input critical pctv/room || true
db_go || true
db_get pctv/room
[ "$RET" = restart ] && reboot
exit 0
