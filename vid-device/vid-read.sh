#!/bin/sh
# Name: vid read
# Author: vid
# DontUseFBInk
# Times page turns with vid's reader, then lets you turn pages yourself.
# Changes nothing in Amazon's system.
D=${VID_US:-/mnt/us}/vid-read
LOG=$D/log.txt
say() { eips 2 2 "$1                              " >/dev/null 2>&1; echo "$1" >> "$LOG"; }

: > "$LOG" || exit 1
bad=0
try() { # book, first chapter, turns, pause in ms, touch
    if [ ! -f "$D/$1" ]; then echo "$1 is missing" >> "$LOG"; bad=1; return; fi
    "$D/vid-read" "$D/$1" "${VID_TMP:-/tmp}" "$3" "$4" "$2" $5 >> "$LOG" 2>&1 || { echo "$1 FAILED, exit code $?" >> "$LOG"; bad=1; }
    sync
}
say "vid read: pages will turn by themselves for about 80 seconds"
try war-and-peace.epub 30 8 800
try kanyasulkam-telugu.epub 2 8 800
try alice-scan.pdf 0 6 4000 touch
if [ $bad -eq 0 ]; then say "vid read: FINISHED. Connect USB."
else say "vid read: problems found. Connect USB."; fi
sync
exit $bad
