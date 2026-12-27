#!/bin/sh
# Runs vid-device/vid-check.sh on the Mac against a pretend Kindle.
cd "$(dirname "$0")/.." || exit 1
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin" "$T/proc" "$T/dev"
echo 'console=x root=/dev/mmcblk0p1 rw' > "$T/proc/cmdline"
printf 'major minor #blocks name\n\n 179 1 2048 mmcblk0p1\n' > "$T/proc/partitions"
dd if=/dev/urandom of="$T/dev/mmcblk0p1" bs=1024 count=2048 2>/dev/null
command -v md5sum >/dev/null || printf '#!/bin/sh\necho "$(md5 -q)  -"\n' > "$T/bin/md5sum"
printf '#!/bin/sh\necho head; echo "/dev/x 9999999 1 $FREE 1%% /mnt/us"\n' > "$T/bin/df"
chmod +x "$T"/bin/*
bad=0
try() { # name, free KB, probe exit code, expected exit code, expected text, image expected
    U="$T/$1"; mkdir -p "$U/vid-check"
    printf '#!/bin/sh\necho probe ran in "$1"\nexit %s\n' "$3" > "$U/vid-check/vid-probe"; chmod +x "$U/vid-check/vid-probe"
    FREE=$2 PATH="$T/bin:$PATH" VID_US="$U" VID_PROC="$T/proc" VID_DEV="$T/dev" sh vid-device/vid-check.sh; rc=$?
    ok=1
    [ $rc -eq "$4" ] && grep -q "$5" "$U/vid-check/log.txt" || ok=0
    if [ "$6" = yes ]; then cmp -s "$U/vid-check/system.img" "$T/dev/mmcblk0p1" || ok=0
    else [ ! -e "$U/vid-check/system.img" ] && [ ! -e "$U/vid-check/system.img.part" ] || ok=0; fi
    if [ $ok = 1 ]; then echo "ok    $1"; else echo "FAIL  $1 (exit $rc)"; cat "$U/vid-check/log.txt"; bad=1; fi
}
try healthy 2700000 0 0 'PASSED, backup saved' yes
try probe-fails 2700000 1 1 'problems found, backup saved' yes
try drive-full 100000 0 0 'PASSED, NO BACKUP' no
echo 'console=x' > "$T/proc/cmdline"
try no-root-partition 2700000 0 0 'PASSED, NO BACKUP' no
exit $bad
