#!/bin/sh
# vid-first.sh on PICTURE | off: the very first picture after the Kindle is turned on.
# Says in one line how it went, or nothing if there is nothing to do.
#
# The small system inside Amazon's kernel shows it, long before the real one starts. It
# takes it from a small file system of its own, 4096 * 7233 bytes into the flash memory,
# which also has the screen's tables. So that nothing else there can change, this never
# mounts it. It writes over the bytes of that one file, 54 sectors, with a file of the
# same size, and only if they are Amazon's picture or the one vid put there. If the
# picture were damaged, the Kindle would say so in its log and start all the same.
DEV=${VID_DEV:-/dev}/mmcblk0
V=${VID_VAR:-/var/local}/vid
TMP=${VID_TMP:-/tmp}
MOUNTS=${VID_MOUNTS:-/proc/mounts}
PATH=$PATH:/sbin:/usr/sbin:/usr/bin
# In sectors of 512 bytes, as is everything below.
AT=64044 LONG=54
AMAZON=${VID_AMAZON:-1038138604 27648}

no() { echo "the very first picture stays as it is: $1"; exit 1; }
picture() { dd if="$DEV" bs=512 skip=$AT count=$LONG 2>/dev/null; }
# Bytes of one sector: which sector, from where, how many.
bytes() { dd if="$DEV" bs=512 skip="$1" count=1 2>/dev/null | dd bs=1 skip="$2" count="$3" 2>/dev/null | od -An -v -tx1 | tr -d ' \n'; }
put() {
    dd if="$1" of="$DEV" bs=512 seek=$AT count=$LONG conv=notrunc 2>/dev/null && sync || return 1
    # What is read now has to come from the flash memory.
    echo 3 > "${VID_CACHES:-/proc/sys/vm/drop_caches}" 2>/dev/null
    picture | cmp -s - "$1"
}

case $1 in
    on)
        new=$TMP/vid-first.new
        { cat "$2" && head -c 512 /dev/zero; } 2>/dev/null | head -c $((LONG * 512)) > "$new"
        [ "$(wc -c < "$2" | tr -d ' ')" = 27535 ] && gzip -t < "$2" 2>/dev/null || no "vid's is not a picture for it"
        ;;
    off)
        new=$V/theirs-first
        [ -e "$new" ] || exit 0
        ;;
    *) echo "vid-first.sh on PICTURE | off"; exit 2 ;;
esac
picture > "$TMP/vid-first.now"
if cmp -s "$TMP/vid-first.now" "$new"; then
    [ "$1" = on ] || rm -f "$V/theirs-first" "$V/first"
    exit 0
fi
[ ! -e "$V/first-failed" ] || exit 1
[ "$(lipc-get-prop com.lab126.powerd battLevel 2>/dev/null || echo 0)" -ge 50 ] || no "the battery is below 50%"
! grep -q ' /mnt/wfm ' "$MOUNTS" || no "Amazon's system is using its place"
# The file's name, where it begins and how long it is; and that it is in one piece.
[ "$(bytes 63980 192 11)$(bytes 63980 218 6)" = 53504c4153487e31475a20c1008f6b0000 ] &&
    [ "$(bytes 57929 260 8)" = c2000000ffffff0f ] || no "it is not where it was"
if [ "$(cksum < "$TMP/vid-first.now")" = "$AMAZON" ]; then
    cp "$TMP/vid-first.now" "$V/theirs-first.new" && mv -f "$V/theirs-first.new" "$V/theirs-first" && sync &&
        cmp -s "$TMP/vid-first.now" "$V/theirs-first" || no "there is no room to keep Amazon's"
elif ! cmp -s "$TMP/vid-first.now" "$V/first"; then
    no "it is not one that is known"
fi
if [ "$1" = off ]; then
    put "$new" || no "Amazon's could not be written"
    rm -f "$V/theirs-first" "$V/first"
    echo "the very first picture is Amazon's again"
    exit 0
fi
# Known before it is there, in case the power goes away in between.
cp "$new" "$V/first" && sync || no "there is no room"
if put "$new"; then
    echo "from now on the very first picture is vid's"
else
    # Once is enough.
    : > "$V/first-failed"
    if put "$TMP/vid-first.now"; then no "it could not be written, so the old one was put back"; fi
    no "it could not be written, and the old one could not be put back"
fi
