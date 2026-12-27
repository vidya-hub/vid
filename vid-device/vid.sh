#!/bin/sh
# Name: vid
# Author: vid
# DontUseFBInk
# Runs vid as the Kindle's only screens. Amazon's power, Wi-Fi and drive services
# stay. Changes no file of Amazon's system. Everything vid writes is in the vid
# folder on the drive, and a few small notes are in /var/local/vid:
#   on        vid starts when the Kindle is turned on
#   starting  the program that was started last, until it has run well
#   good      the program that has run well
#   amazon    the next start is for Amazon's screens
#   vid.sh    this script, for a start while a computer has the drive
#   late      what goes into the log when the drive is back
#   boot      the pictures for the start, as in the vid folder
#   picture   the first picture of the start is vid's
#   theirs    the one that was there before, for when vid no longer starts by itself
#   first, theirs-first, first-failed   the same for the very first one, see vid-first.sh
#
# From the library: Amazon's screens are shut down first.
# "boot", from vid.conf: they have not started yet, and start if this ends.
US=${VID_US:-/mnt/us}
TMP=${VID_TMP:-/tmp}
V=${VID_VAR:-/var/local}/vid
D=$US/vid
LOG=$D/vid-log.txt
PID=$TMP/vid.pid
PATH=$PATH:/sbin:/usr/sbin:/usr/bin

if [ "$1" != run ] && [ "$1" != boot ]; then
    # A second tap on the icon must not start a second vid.
    [ -f "$PID" ] && kill -0 "$(cat "$PID")" 2>/dev/null && exit 0
    # From a copy in memory, so that a computer can have the drive. In a session
    # of its own, because the program that started this is about to be stopped.
    # The library may have started it under another name.
    cp "$US/documents/vid.sh" "$TMP/vid.sh" || cp "$0" "$TMP/vid.sh" || exit 1
    cd / || exit 1
    setsid sh "$TMP/vid.sh" run < /dev/null > /dev/null 2>&1 &
    exit 0
fi

mode=$1
cd / || exit 0
echo $$ > "$PID"
trap 'rm -f "$PID"; [ -n "$served" ] && kill $served 2>/dev/null' EXIT
stop='' served='' child='' first='' mistakes=0 again='' noted='' early=1
# What happens while a computer has the drive, or before the last log is put away,
# is written down after that.
say() {
    if [ -z "$early" ] && [ -d "$D" ]; then
        [ -s "$V/late" ] && cat "$V/late" >> "$LOG" && rm -f "$V/late"
        echo "$(date '+%F %T') $1" >> "$LOG"
    else
        echo "$(date '+%F %T') $1" >> "$V/late"
    fi
} 2>/dev/null
# vid's own picture for the start. Amazon's start-up looks for one at $START before it
# takes its own. If that could not draw it, the whole start would stop there. So it
# gets there only after the same program has just drawn it without a mistake.
# vid draws it at every start all the same: on the Kindle Amazon's picture was still
# seen, although vid's was in its place.
START=${VID_VAR:-/var/local}/eink/images/splash
SAY='-x 136 -y 950'
drawn=''
there() { cmp -s "$V/boot/vid-boot.png" "$START.png"; }
picture() {
    drawn=''
    for new in "$D"/vid-boot/*.png; do
        old=$V/boot/${new##*/}
        [ -s "$new" ] && ! cmp -s "$new" "$old" || continue
        mkdir -p "$V/boot"
        cp "$new" "$old.new" && mv -f "$old.new" "$old"
    done
    if [ ! -s "$V/boot/vid-boot.png" ]; then
        say "there is no picture for the start"
        return 1
    fi
    if ! eips -f -g "$V/boot/vid-boot.png"; then
        say "the Kindle cannot draw the picture for the start"
        return 1
    fi
    drawn=1
    [ "$1" != first ] || say "drew vid's picture for the start$(there && echo ', which was in its place too')"
    { [ -e "$V/on" ] && ! there; } || return 0
    if place; then
        say "from now on the Kindle starts with vid's picture"
    else
        say "the picture for the start could not be put in place: $(ls -ld "${START%/*}" "$START".* 2>&1 | tr '\n' ';')"
    fi
    return 0
} > /dev/null 2>&1
# When a language is chosen, Amazon's language program makes pictures of its own and
# turns the folder into a link to them. One that is there already is kept in "theirs".
place() {
    folder=${START%/*}
    if [ ! -d "$folder" ]; then
        # A link to nowhere.
        [ ! -L "$folder" ] || rm -f "$folder"
        mkdir -p "$folder" || return 1
    fi
    cp "$V/boot/vid-boot.png" "$START.new" && sync && cmp -s "$V/boot/vid-boot.png" "$START.new" || return 1
    if [ ! -e "$V/picture" ]; then
        mkdir -p "$V/theirs" || return 1
        for end in png raw raw.gz; do
            [ -e "$START.$end" ] || [ -L "$START.$end" ] || continue
            mv -f "$START.$end" "$V/theirs/splash.$end" || return 1
        done
        : > "$V/picture"
    fi
    # These would be shown instead.
    rm -f "$START.raw" "$START.raw.gz"
    mv -f "$START.new" "$START.png" && sync && there
}
# A few words below the picture, or without it.
words() {
    if [ -n "$drawn" ] && [ -s "$V/boot/vid-say-$1.png" ]; then
        eips $SAY -g "$V/boot/vid-say-$1.png" > /dev/null 2>&1 && return
    fi
    shift
    [ -z "$1" ] || tell "$@"
}
tell() { eips -c; eips 2 20 "$1"; [ -n "$2" ] && eips 2 22 "$2"; } > /dev/null 2>&1
ask() { lipc-get-prop "$1" "$2" 2>/dev/null; }

# Whether a computer has the drive, or is just taking it (1 on, 2 starting).
away() {
    [ -d "$US/documents" ] || return 0
    case $(ask com.lab126.volumd driveModeState) in 1 | 2) return 0;; esac
    return 1
}
# A computer is about to have the drive. Waits until it is back.
lent() {
    say "a computer gets the drive"
    tries=0
    while [ -d "$D" ]; do
        [ -n "$stop" ] && return
        tries=$((tries + 1))
        # The computer did not want it.
        [ $tries -gt 20 ] && say "the drive stayed" && return
        sleep 1
    done
    while [ ! -d "$US/documents" ]; do
        [ -n "$stop" ] && return
        sleep 1
    done
    say "the drive is back"
}

# Nothing of vid is on the screen yet, so the reader has to be told.
wait_for_drive() {
    picture "$1"
    words drive "The drive is with a computer." "Unplug the Kindle to start vid."
    lent
}
# The Kindle goes down, and Amazon's screens must not start before it does.
down() { [ "$mode" = boot ] && initctl stop --no-wait x > /dev/null 2>&1; exit 0; }

# Which program this is. Only needed if there is one to go back to.
stamp() { if [ -f "$D/vid-kindle.before" ]; then cksum < "$D/vid-kindle"; else echo any; fi; }
# Goes back to the program before this one, if this one has never run well.
back() {
    [ -f "$D/vid-kindle.before" ] && [ "$(stamp)" != "$(cat "$V/good" 2>/dev/null)" ] || return 1
    say "this version does not work, back to the one before"
    mv -f "$D/vid-kindle" "$D/vid-kindle.bad" && mv -f "$D/vid-kindle.before" "$D/vid-kindle" && sync
}

mkdir -p "$V" 2>/dev/null
look=''
if [ "$mode" = boot ]; then
    # Only there while something is looked for, see vid-look.sh.
    if cp "$D/vid-look.sh" "$TMP/vid-look.sh" 2>/dev/null; then
        look=1
        sh "$TMP/vid-look.sh" early > /dev/null 2>&1
    fi
    trap 'stop=1' TERM INT HUP
    # With the cable in, a computer takes the drive as soon as it can.
    if [ ! -e "$V/amazon" ] && away; then
        wait_for_drive first
        [ -n "$stop" ] && down
        [ -e "$US/vid-off.txt" ] && exit 0
    fi
fi
# Keep the last log and this one.
[ -f "$LOG" ] && mv -f "$LOG" "$D/vid-log-before.txt"
early=''
if [ "$mode" = boot ]; then
    # Whenever this ends here, Amazon's screens start.
    if [ -e "$V/amazon" ]; then
        rm -f "$V/amazon"
        say "Amazon's screens, this once"
        exit 0
    fi
    if [ -e "$V/starting" ] && ! back; then
        # vid can be started from the library. When it has run well there, it starts
        # by itself again.
        say "vid did not run well the last time, so Amazon's screens start"
        exit 0
    fi
    cp "$US/documents/vid.sh" "$V/vid.new" 2>/dev/null && mv -f "$V/vid.new" "$V/vid.sh"
    picture first || tell "vid is starting"
    first=''
    if [ -n "$drawn" ] && [ -e "$V/on" ] && cp "$D/vid-boot/vid-first.raw.gz" "$D/vid-first.sh" "$TMP/" 2>/dev/null; then
        first=1
    fi
    # vid needs to know about the battery and the light.
    tries=0
    while [ -z "$stop$(ask com.lab126.powerd battLevel)" ] && [ $tries -lt 15 ]; do
        tries=$((tries + 1))
        sleep 1
    done
else
    say "shutting down Amazon's screens"
    # Some of them tell every program to stop when they do.
    trap '' TERM HUP
    # Amazon's home screen crashes when it is told to stop. Its crash reporter would
    # hold everything up for that and put a report into the library, so it goes first.
    stop stackdumpd > /dev/null 2>&1
    stop lab126_gui > /dev/null 2>&1
    sleep 1
    stop x > /dev/null 2>&1
    picture || tell "vid is starting"
fi
# Told to stop: pass it on, so that vid saves what is open.
trap 'stop=1; [ -n "$child" ] && kill "$child" 2>/dev/null' TERM INT HUP

# Amazon's power service ignores its button until the home screen (kaf) says that
# it has started and the start picture (blanket) is gone. Neither runs now, so
# somebody else has to say so. Without that the Kindle never sleeps, and its light
# stays on. The drive service lends the drive only after the home screen has told
# everybody that it has started, so that is said as well when vid is up.
cat > "$TMP/vid-answers.lua" <<'L'
package.cpath = "/usr/lib/lua/?.so;" .. package.cpath
require("liblipclua")
local service, kind, name, value, event = arg[1], arg[2], arg[3], arg[4], arg[5]
local handle, _, why = lipc.init(service)
if not handle then error(service .. ": " .. tostring(why)) end
local property
if kind == "int" then
    property = handle:register_int_property(name, "r")
    property.value = tonumber(value)
else
    property = handle:register_string_property(name, "r")
    property.value = value
end
if event then
    os.execute("sleep 10")
    handle:send_event(event)
end
while true do os.execute("sleep 3600") end
L
serve() { lua "$TMP/vid-answers.lua" "$@" < /dev/null > "$TMP/vid-answers.txt" 2>&1 & served="$served $!"; }
answered() { [ "$(ask com.lab126.kaf frameworkStarted)" = 1 ] && [ "$(ask com.lab126.blanket load)" = vid ]; }
answer() {
    tries=0
    until answered; do
        if [ $tries -ge 5 ]; then
            say "the power button will not work: $(head -n 1 "$TMP/vid-answers.txt")"
            return
        fi
        tries=$((tries + 1))
        [ -n "$served" ] && kill $served 2>/dev/null
        served=''
        if [ "$mode" = boot ]; then serve com.lab126.kaf int frameworkStarted 1 FrameworkStarted
        else serve com.lab126.kaf int frameworkStarted 1; fi
        serve com.lab126.blanket string load vid
        sleep 1
    done
    [ $tries -gt 0 ] && say "the power service has its answers"
}

# Amazon's updates could put its own system over vid. They run without its screens
# too, so they are stopped for as long as vid runs. A restart brings them back.
no_updates() {
    for job in otaupd otav3; do initctl stop --no-wait $job; done > /dev/null 2>&1
    case "$(initctl status otaupd 2>&1) $(initctl status otav3 2>&1)" in
        *start/*) say "Amazon's updates could not be stopped" ;;
        *stop/*stop/*) say "Amazon's updates are off" ;;
        *) say "it is not known whether Amazon's updates are off" ;;
    esac
}

# Amazon's services for its store and its reports, which nothing here needs: messages
# from the store (todo), loading what it sells (tmd), reports to Amazon (phd, perfd,
# stackdumpd), settings from Amazon (rcm) and archive. The power service asks appmgrd
# and dynconfig, so these stay, as does all for power, Wi-Fi and the drive.
STORE='todo tmd phd perfd stackdumpd rcm archive'
no_store() {
    for job in $STORE; do initctl stop --no-wait $job; done > /dev/null 2>&1
}
# Some of them start late, so they are told twice, and then looked at.
no_store_later() {
    sleep 20
    no_store
    sleep 2
    left=''
    for job in $STORE; do
        case "$(initctl status $job 2>&1)" in *start/*) left="$left $job" ;; esac
    done
    if [ -z "$left" ]; then say "Amazon's store and reports are off"; else say "still running:$left"; fi
}

answer
no_updates
# Without these again, if the Kindle should ever need them: an empty vid-keep.txt.
if [ ! -e "$D/vid-keep.txt" ]; then
    no_store
    no_store_later > /dev/null 2>&1 &
fi
# Amazon's screens would have the power service turn the light on.
[ "$mode" = boot ] && lipc-set-prop com.lab126.powerd flStartup 1 > /dev/null 2>&1
# vid turns the first into the second when it has run well.
VID_STARTING=$V/starting VID_GOOD=$V/good
export VID_STARTING VID_GOOD
while :; do
    answer
    [ -n "$stop" ] && break
    if away; then
        wait_for_drive
        [ -n "$stop" ] && break
    fi
    if [ -z "$noted" ]; then
        stamp > "$V/starting" 2>/dev/null
        sync
        noted=1
    fi
    say "starting"
    # Every start, to see how it goes over weeks.
    [ -n "$again" ] || echo "$(date '+%F %T') $mode, $(cut -d. -f1 /proc/uptime 2>/dev/null) s after power on, battery $(ask com.lab126.powerd battLevel)%" >> "$D/vid-starts.txt" 2>/dev/null
    begun=$(date +%s)
    "$D/vid-kindle" "$D" $again >> "$LOG" 2>&1 &
    child=$!
    if [ -n "$first" ]; then
        first=''
        # Not before vid has run well for a while. The drive may be gone by then.
        (sleep 25
        said=$(sh "$TMP/vid-first.sh" on "$TMP/vid-first.raw.gz" 2>&1)
        [ -z "$said" ] || say "$said") > /dev/null 2>&1 &
    fi
    if [ -n "$look" ]; then
        look=''
        (sleep 3; exec nice -n 19 sh "$TMP/vid-look.sh" late) > /dev/null 2>&1 &
    fi
    wait "$child"; code=$?
    # A signal ends the first wait early.
    while kill -0 "$child" 2>/dev/null; do wait "$child"; code=$?; done
    child=''
    say "ended with $code"
    [ -n "$stop" ] && break
    # From now on it goes on where it was.
    again=again
    case $code in
        10) lent; [ -n "$stop" ] && break; mistakes=0; continue ;;
        # An update has put a newer vid in the place of the one that ran.
        13) say "a newer vid is here"; mistakes=0; noted=''; continue ;;
        11 | 12 | 0) ;;
        # The drive was taken from under it. That is no mistake.
        *) [ -d "$US/documents" ] || continue ;;
    esac
    case $code in
        11) sync; shutdown -r now && break ;;
        12) sync; shutdown -P now && break ;;
        # The system is going down, and is about to stop this as well.
        0) sleep 5; [ -n "$stop" ] && break ;;
    esac
    # Mistakes far apart are counted afresh.
    [ $(($(date +%s) - begun)) -gt 300 ] && mistakes=0
    mistakes=$((mistakes + 1))
    # It may be the open book that makes it stop, so then it begins on Home.
    [ $mistakes -ge 2 ] && again=''
    if [ $mistakes -ge 3 ]; then
        if back; then
            mistakes=0
            stamp > "$V/starting"
            continue
        fi
        # A fresh start is the surest way to Amazon's screens.
        say "too many mistakes, the Kindle restarts with Amazon's screens"
        picture
        words stopped "vid stopped 3 times. The Kindle restarts."
        rm -f "$V/starting"
        : > "$V/amazon"
        sync
        sleep 5
        shutdown -r now
        break
    fi
    sleep 1
done
down
