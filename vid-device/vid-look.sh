#!/bin/sh
# Finds out where a picture on the screen during the start comes from. vid.sh runs
# it when it lies in the vid folder, once: when it is done it takes itself away.
# It only reads from the Kindle, and writes to vid/vid-look on the drive.
#
#   early   before vid has drawn anything: keeps what is on the screen
#   late    when vid runs: the parts that work before the system does
US=${VID_US:-/mnt/us}
TMP=${VID_TMP:-/tmp}
DEV=${VID_DEV:-/dev}
VAR=${VID_VAR:-/var/local}
D=$US/vid
OUT=$D/vid-look
if [ "$1" = early ]; then
    head -c 6307840 "$DEV/fb0" > "$TMP/vid-look.screen" 2>/dev/null
    cat /proc/uptime > "$TMP/vid-look.when" 2>/dev/null
    exit 0
fi
[ -d "$D" ] && mkdir -p "$OUT" || exit 0
# Bytes from..to of the flash memory, in blocks of 4096.
part() { dd if="$DEV/mmcblk0" bs=4096 skip="$1" count="$2" 2>/dev/null; }
{
    echo "vid.sh began after $(cat "$TMP/vid-look.when") seconds"
    echo "== the screen"
    for name in virtual_size stride bits_per_pixel pan rotate; do
        echo "$name $(cat /sys/class/graphics/fb0/$name 2>/dev/null)"
    done
    echo "== the start, in seconds"
    cat "$TMP/milestones" 2>/dev/null
    echo "== pictures"
    ls -laL "$VAR/eink/images/" 2>&1
    ls -ld "$VAR/eink/images" 2>&1
    echo "== parts of the flash memory"
    cat /proc/partitions 2>/dev/null
    for name in "$DEV"/mmcblk0p*; do
        name=${name##*/}
        echo "$name from $(cat "/sys/block/mmcblk0/$name/start" 2>/dev/null)"
    done
    echo "== what the start says about the screen"
    grep -iE 'display|eips|epdc|splash|waveform' /var/log/messages 2>/dev/null | tail -n 60
} > "$OUT/facts.txt"
gzip -c "$TMP/vid-look.screen" > "$OUT/screen.gz"
# The Kindle may be restarted any moment.
sync
rm -f "$TMP/vid-look.screen" "$TMP/vid-look.when"
# Not all of it, because the Kindle's serial number and keys are there as well: the
# first program, up to 252 KB; the kernel, if it is where it should be; and the
# small file system with the screen's tables, that Amazon also puts pictures into.
dd if="$DEV/mmcblk0" bs=1024 skip=1 count=251 2>/dev/null | gzip > "$OUT/first.gz"
if [ "$(part 65 1 | head -c 4 | od -An -tx1 | tr -d ' \n')" = 27051956 ]; then
    part 65 2048 | gzip > "$OUT/kernel.gz"
else
    echo "the kernel is not where it was looked for" >> "$OUT/facts.txt"
fi
part 7233 959 | gzip > "$OUT/tables.gz"
echo complete >> "$OUT/facts.txt"
sync
rm -f "$D/vid-look.sh"
