#!/bin/sh
# Name: vid check
# Author: vid
# DontUseFBInk
# Tests vid's Rust programs on this Kindle and copies Amazon's system partition
# to the drive as a backup. Changes nothing in Amazon's system.
U=${VID_US:-/mnt/us}
PROC=${VID_PROC:-/proc}
DEV=${VID_DEV:-/dev}
D=$U/vid-check
LOG=$D/log.txt

say() { eips 2 2 "$1                              " >/dev/null 2>&1; echo "$1" >> "$LOG"; }

mkdir -p "$D" || exit 1
: > "$LOG"
[ -f "$D/vid-probe" ] || { say "vid check: vid-probe is missing"; exit 1; }

say "vid check: testing, about 20 seconds"
"$D/vid-probe" "$D" >> "$LOG" 2>&1
rc=$?
echo "vid-probe exit code $rc" >> "$LOG"

backup() {
    part=$(tr ' ' '\n' < "$PROC/cmdline" | sed -n 's|^root=/dev/\(mmcblk[0-9]*p[0-9]*\)$|\1|p' | head -n 1)
    [ -n "$part" ] || { say "vid check: system partition not found"; return 1; }
    size=$(awk -v p="$part" '$4 == p {print $3}' "$PROC/partitions")
    free=$(df -k "$U" | tail -n 1 | awk '{print $(NF-2)}')
    echo "system partition $part: $size KB, drive free: $free KB" >> "$LOG"
    [ "${size:-0}" -gt 0 ] || { say "vid check: system partition size unknown"; return 1; }
    [ "${free:-0}" -gt $((size + 204800)) ] || { say "vid check: not enough space for the backup"; return 1; }
    say "vid check: copying the system, a few minutes at most"
    rm -f "$D/system.img" "$D/system.md5"
    tee "$D/system.img.part" < "$DEV/$part" | md5sum | awk '{print $1}' > "$D/system.md5" || return 1
    sync
    [ "$(wc -c < "$D/system.img.part")" -eq $((size * 1024)) ] || { say "vid check: the backup is incomplete"; return 1; }
    mv "$D/system.img.part" "$D/system.img"
}

if backup; then saved="backup saved"; else saved="NO BACKUP"; rm -f "$D/system.img.part"; fi
sync
if [ $rc -eq 0 ]; then say "vid check: PASSED, $saved. Connect USB."
else say "vid check: problems found, $saved. Connect USB."; fi
exit $rc
