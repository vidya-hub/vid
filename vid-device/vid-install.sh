#!/bin/sh
# vid-install.sh on|off: whether vid starts when the Kindle is turned on.
# "on" puts one small file into Amazon's system, and "off" takes it away. No file
# of Amazon's is changed. Says in one line how it went.
ROOT=${VID_ROOT:-}
V=${VID_VAR:-/var/local}/vid
JOBS=$ROOT/etc/upstart
HERE=$(cd "$(dirname "$0")" && pwd) || exit 1
PATH=$PATH:/sbin:/usr/sbin:/usr/bin

no() { echo "$1"; exit 1; }
# The system can only be written to in between.
open() { trap 'sync; mount -o remount,ro /' EXIT; mount -o remount,rw / || no "The Kindle's system cannot be changed."; }

case $1 in
    on)
        battery=$(lipc-get-prop com.lab126.powerd battLevel 2>/dev/null)
        [ "${battery:-0}" -ge 50 ] || no "Please charge the Kindle to 50% first."
        # It was made for a system that works like this one.
        grep -q '^start on x_should_start' "$JOBS/x.conf" 2>/dev/null &&
            grep -q '5\.16\.2\.1\.1' "$ROOT/etc/prettyversion.txt" 2>/dev/null ||
            no "This Kindle's system is not the one vid was made for."
        [ -s "$HERE/vid.conf" ] || no "A file of vid is missing: vid.conf"
        mkdir -p "$V" || no "The Kindle has no room for it."
        if ! cmp -s "$HERE/vid.conf" "$JOBS/vid.conf"; then
            free=$(df -k "$ROOT/" | tail -n 1 | awk '{ print $(NF - 2) }')
            [ "${free:-0}" -ge 1024 ] || no "The Kindle's system has no room for it."
            open
            # Whole or not at all, even if the power fails. Under another name the
            # system does not look at it.
            cp "$HERE/vid.conf" "$JOBS/vid.new" && chmod 644 "$JOBS/vid.new" && sync &&
                cmp -s "$HERE/vid.conf" "$JOBS/vid.new" && mv -f "$JOBS/vid.new" "$JOBS/vid.conf" ||
                { rm -f "$JOBS/vid.new"; no "The file could not be written."; }
            sync
        fi
        # The system has to understand it, or it would never be started.
        tries=0
        until initctl status vid 2>/dev/null | grep -q '^vid '; do
            tries=$((tries + 1))
            if [ $tries -gt 5 ]; then
                rm -f "$JOBS/vid.conf"
                no "The Kindle does not accept the start file, so it was taken away again."
            fi
            initctl reload-configuration > /dev/null 2>&1
            sleep 1
        done
        cp "$HERE/../documents/vid.sh" "$V/vid.sh" 2>/dev/null
        rm -f "$V/starting" "$V/amazon"
        : > "$V/on" || no "The Kindle has no room for it."
        sync
        echo "vid now starts when the Kindle is turned on."
        ;;
    off)
        # From here on it does nothing, even if the file stays.
        rm -f "$V/on" "$V/starting" "$V/amazon" "$V/vid.sh"
        # The Kindle's own pictures come back too.
        said=$(sh "$HERE/vid-first.sh" off 2>&1)
        [ -z "$said" ] || echo "$(date '+%F %T') $said" >> "$V/late"
        rm -f "$V/first-failed"
        images=${V%/vid}/eink/images
        [ ! -e "$V/picture" ] || rm -f "$images/splash.png"
        rm -f "$images/splash.new"
        for old in "$V"/theirs/splash.*; do
            [ -e "$old" ] || [ -L "$old" ] || continue
            mv -f "$old" "$images/"
        done
        rm -f "$V/picture"
        rm -rf "$V/boot"
        rmdir "$V/theirs" 2>/dev/null
        if [ -e "$JOBS/vid.conf" ]; then
            open
            rm -f "$JOBS/vid.conf" "$JOBS/vid.new"
        fi
        echo "Amazon's screens start again when the Kindle is turned on."
        ;;
    *) echo "vid-install.sh on|off"; exit 2 ;;
esac
