#!/bin/sh
# Runs vid-device/vid.sh on the Mac with a pretend vid that ends in various ways,
# and pretend system programs that only write down that they were called.
cd "$(dirname "$0")/.." || exit 1
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin"
for name in eips stop shutdown; do printf '#!/bin/sh\necho %s "$@" >> "$CALLS"\n' $name > "$T/bin/$name"; done
# Knows which services were stopped.
cat > "$T/bin/initctl" <<'X'
#!/bin/sh
case $1 in
    stop) case $3 in ota*) echo "initctl $*" >> "$CALLS";; esac; : > "$VID_TMP/stopped.$3";;
    status) if [ -e "$VID_TMP/stopped.$2" ]; then echo "$2 stop/waiting"; else echo "$2 start/running"; fi;;
esac
X
# The Kindle's takes whole seconds only.
printf '#!/bin/sh\ncase $1 in *[!0-9]*) exit 1;; esac\nexec /bin/sleep 0.05\n' > "$T/bin/sleep"
# What lua offers can be asked for until lua ends.
cat > "$T/bin/lua" <<'X'
#!/bin/sh
echo "lua $2" >> "$CALLS"
[ -e "$VID_US/no-lua" ] && { echo "no such library" >&2; exit 1; }
trap 'rm -f "$VID_TMP/$2.$4"; exit' TERM
echo "$5" > "$VID_TMP/$2.$4"
while :; do /bin/sleep 0.05; done
X
printf '#!/bin/sh\ncat "$VID_TMP/$1.$2"\n' > "$T/bin/lipc-get-prop"
printf '#!/bin/sh\n:\n' > "$T/bin/sync"
# macOS has none.
printf '#!/bin/sh\nexec "$@"\n' > "$T/bin/setsid"
chmod +x "$T"/bin/*
bad=0
until_there() { # a file, for 10 seconds at the most
    tries=0
    while [ ! -e "$1" ] && [ $tries -lt 200 ]; do /bin/sleep 0.05; tries=$((tries + 1)); done
}
# A new program takes long to start for the first time, longer than vid.sh waits here,
# where a second is a twentieth of one.
CALLS=/dev/null VID_US=$T VID_TMP=$T "$T/bin/lua" - warm - up 1 & warm=$!
until_there "$T/warm.up"
for name in "$T"/bin/lipc-get-prop "$T"/bin/sleep; do VID_TMP=$T "$name" 0 0 > /dev/null 2>&1; done
kill $warm; wait $warm 2> /dev/null
try() { # name, exit codes in turn, expected starts, how many of them go on in the open book, expected last call
    U="$T/$1"; mkdir -p "$U/vid" "$U/documents" "$U/tmp"
    echo old > "$U/vid/vid-log.txt"; : > "$U/calls"
    echo "$2" | tr ' ' '\n' > "$U/codes"
    cat > "$U/vid/vid-kindle" <<X
#!/bin/sh
echo "start \$2" >> "$U/starts"
code=\$(sed -n "\$(grep -c start "$U/starts")p" "$U/codes")
case "\$code" in
    kill) kill -9 \$\$;;
    wait) trap 'echo saved >> "$U/starts"; exit 0' TERM; : > "$U/ready"; while :; do /bin/sleep 0.05; done;;
    swap) cp "$U/vid/vid-kindle" "$U/vid/vid-kindle.before"; { cat "$U/vid/vid-kindle"; echo '# new'; } > "$U/vid/new"
        chmod +x "$U/vid/new"; mv "$U/vid/new" "$U/vid/vid-kindle"; exit 13;;
    lent) mv "$U/vid" "$U/away"; mv "$U/documents" "$U/away-too"; : > "$U/lent"; exit 10;;
esac
exit "\$code"
X
    chmod +x "$U/vid/vid-kindle"
    cp vid-device/vid.sh "$U/documents/vid.sh"
    [ "$1" = t-no-answers ] && : > "$U/no-lua"
    export PATH="$T/bin:$OLD" CALLS="$U/calls" VID_US="$U" VID_TMP="$U/tmp" VID_VAR="$U/var"
    ok=1 told=''
    # As the library starts it. A copy goes on in the background.
    $SHELL_USED "$U/documents/vid.sh" || ok=0
    case "$2" in
        lent*)
            until_there "$U/lent"
            /bin/sleep 0.4
            # Not while the computer has the drive.
            [ "$(grep -c start "$U/starts")" -eq 1 ] || ok=0
            mv "$U/away" "$U/vid"; mv "$U/away-too" "$U/documents";;
    esac
    case "$2" in
        *wait)
            until_there "$U/ready"
            # A second start while it runs must do nothing.
            $SHELL_USED "$U/documents/vid.sh" || ok=0
            /bin/sleep 0.2
            kill "$(cat "$U/tmp/vid.pid")"; told=1;;
    esac
    # Until it is over.
    tries=0
    while { [ ! -s "$U/starts" ] || [ -e "$U/tmp/vid.pid" ]; } && [ $tries -lt 200 ]; do /bin/sleep 0.05; tries=$((tries + 1)); done
    PATH=$OLD
    [ "$(grep -c start "$U/starts")" -eq "$3" ] || ok=0
    [ "$(grep -c again "$U/starts")" -eq "$4" ] || ok=0
    [ -z "$told" ] || grep -q saved "$U/starts" || ok=0
    # Amazon's screens are shut down once, before anything else, in this order.
    [ "$(head -3 "$U/calls" | tr '\n' ',')" = "stop stackdumpd,stop lab126_gui,stop x," ] && [ "$(grep -c stop.x "$U/calls")" -eq 1 ] || ok=0
    # Amazon's updates are stopped once, whatever happens later.
    [ "$(grep -c 'initctl stop --no-wait ota' "$U/calls")" -eq 2 ] && [ "$(grep -c 'updates are off' "$U/vid/vid-log.txt")" -eq 1 ] || ok=0
    # And its store and reports, which are looked at a little later.
    until_there "$U/tmp/stopped.archive"
    tries=0
    until grep -q 'store and reports are off' "$U/vid/vid-log.txt" "$U/vid/vid-log-before.txt" || [ $tries -ge 60 ]; do /bin/sleep 0.05; tries=$((tries + 1)); done
    [ $tries -lt 60 ] && [ ! -e "$U/tmp/stopped.appmgrd" ] && [ ! -e "$U/tmp/stopped.dynconfig" ] || ok=0
    grep -q 'run, .*after power on' "$U/vid/vid-starts.txt" || ok=0
    # The power service gets its answers while vid runs, and not after it.
    if [ -e "$U/no-lua" ]; then grep -q 'will not work: no such library' "$U/vid/vid-log.txt" || ok=0
    else
        # It asks again if they take long, which they may on a busy computer.
        [ "$(grep -c lua "$U/calls")" -ge 2 ] && grep -q 'has its answers' "$U/vid/vid-log.txt" || ok=0
        /bin/sleep 0.2
        ! ls "$U/tmp" | grep -q com.lab126 || ok=0
    fi
    if [ "$5" = none ]; then ! grep -q shutdown "$U/calls" || ok=0
    else [ "$(tail -1 "$U/calls")" = "$5" ] && [ "$(grep -c shutdown "$U/calls")" -eq 1 ] || ok=0; fi
    [ ! -e "$U/tmp/vid.pid" ] && grep -q old "$U/vid/vid-log-before.txt" && grep -q ended "$U/vid/vid-log.txt" || ok=0
    if [ $ok = 1 ]; then echo "ok    $SHELL_USED $1"
    else echo "FAIL  $SHELL_USED $1"; cat "$U/starts" "$U/calls" "$U/vid/vid-log.txt"; bad=1; fi
}
OLD=$PATH
for SHELL_USED in dash "bash --posix"; do
    rm -rf "$T"/t-*
    try t-restart 11 1 0 'shutdown -r now'
    try t-turn-off 12 1 0 'shutdown -P now'
    try t-told-to-stop wait 1 0 none
    try t-cable 'lent wait' 2 1 none
    try t-cable-without-drive '10 10 10 10 12' 5 4 'shutdown -P now'
    try t-one-crash '1 12' 2 1 'shutdown -P now'
    # The mistakes of the one before do not count for the new one.
    try t-updated '1 1 13 1 1 12' 6 3 'shutdown -P now'
    # A new one that never runs well makes room for the one before it.
    try t-bad-update 'swap 1 1 1 12' 5 2 'shutdown -P now'
    B="$T/t-bad-update"
    [ -e "$B/vid/vid-kindle.bad" ] && [ ! -e "$B/vid/vid-kindle.before" ] && ! grep -q '^# new' "$B/vid/vid-kindle" &&
        grep -q 'back to the one before' "$B/vid/vid-log.txt" || { echo "FAIL  the way back from an update"; bad=1; }
    try t-killed 'kill kill wait' 3 1 none
    try t-ended-alone '0 12' 2 1 'shutdown -P now'
    try t-no-answers 12 1 0 'shutdown -P now'
    try t-keeps-crashing '1 134 1 0' 3 1 'shutdown -r now'
    [ -e "$T/t-keeps-crashing/var/vid/amazon" ] && [ -e "$T/t-cable/var/vid/starting" ] || { echo "FAIL  the notes for the next start"; bad=1; }
done
exit $bad
