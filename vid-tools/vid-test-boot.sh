#!/bin/sh
# Turns a pretend Kindle on again and again on the Mac: runs the script inside
# vid-device/vid.conf, vid.sh and vid-install.sh with a pretend vid and pretend
# system programs, and tries every way back to Amazon's screens.
cd "$(dirname "$0")/.." || exit 1
if [ -z "$1" ]; then
    # In both shells at the same time.
    sh vid-tools/vid-test-boot.sh dash & first=$!
    sh vid-tools/vid-test-boot.sh bash; second=$?
    wait $first && exit $second
    exit 1
fi
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
OLD=$PATH bad=0
mkdir -p "$T/bin"
stub() { printf '#!/bin/sh\n%s\n' "$2" > "$T/bin/$1"; chmod +x "$T/bin/$1"; }
for name in stop shutdown lipc-set-prop mount; do stub $name "echo $name \"\$@\" >> \"\$CALLS\""; done
stub sync :
# A computer can take the drive while the first words are shown.
stub eips 'echo "eips $*" >> "$CALLS"; [ ! -e "$VID_ROOT/take" ] || { rm "$VID_ROOT/take"; lend; }
# It cannot draw what is not a picture.
for file; do :; done
case " $* " in *" -g "*) head -c 4 "$file" 2>/dev/null | grep -q PNG;; esac'
# The drive goes to a computer, and comes back after a while.
stub lend 'cd "$VID_ROOT"; mkdir away; mv vid documents away/; echo 1 > drive-state
( /bin/sleep "${LENT-0.6}"; rm drive-state; mv away/* .; rmdir away ) > /dev/null 2>&1 &'
stub sleep 'case $1 in *[!0-9]*) exit 1;; esac; exec /bin/sleep 0.03'
stub sh "exec $T/bin/the-sh \"\$@\""
stub lipc-get-prop 'case $2 in battLevel) echo "${BATTERY-80}";; driveModeState) cat "$VID_ROOT/drive-state" 2>/dev/null || echo 0;; *) cat "$VID_TMP/$1.$2" 2>/dev/null;; esac'
stub lua 'echo "lua $2 $6" >> "$CALLS"; trap "rm -f \"$VID_TMP/$2.$4\"; exit" TERM; echo "$5" > "$VID_TMP/$2.$4"; while :; do /bin/sleep 0.03; done'
stub initctl 'echo "initctl $*" >> "$CALLS"
[ "$1" != status ] || { [ -e "$VID_ROOT/etc/upstart/vid.conf" ] && [ ! -e "$VID_ROOT/deaf" ] && echo "vid stop/waiting"; }'
new() { # a Kindle on which vid starts by itself, with these ends of the pretend vid
    U="$T/$SHELL_NAME-$1"; ok=1 what=$1
    mkdir -p "$U/vid" "$U/documents" "$U/tmp" "$U/var/vid" "$U/etc/upstart"
    : > "$U/calls"; : > "$U/starts"; : > "$U/var/vid/on"
    echo "$2" | tr ' ' '\n' > "$U/codes"
    program new > "$U/vid/vid-kindle"; chmod +x "$U/vid/vid-kindle"
    cp vid-device/vid.sh "$U/documents/"; cp vid-device/vid-install.sh vid-device/vid-first.sh vid-device/vid.conf "$U/vid/"
    echo 'start on x_should_start' > "$U/etc/upstart/x.conf"; echo 'Kindle 5.16.2.1.1 (x)' > "$U/etc/prettyversion.txt"
    export CALLS="$U/calls" VID_US="$U" VID_TMP="$U/tmp" VID_VAR="$U/var" VID_ROOT="$U" BATTERY=80
    # The script in vid.conf, with the pretend folders.
    sed -n '/^script$/,/^end script$/p' vid-device/vid.conf | sed '1d;$d' |
        sed "s#/tmp/#$U/tmp/#g; s#/var/local/#$U/var/#g; s#/mnt/us/#$U/#g" > "$U/job"
}
program() { cat <<X
#!/bin/sh
echo "$1 \$2" >> "$U/starts"
code=\$(sed -n "\$(wc -l < "$U/starts" | tr -d ' ')p" "$U/codes")
case "\$code" in
    well*) mv "\$VID_STARTING" "\$VID_GOOD"; code=\${code#well};;
    take) lend; exit 1;;
    wait) trap 'echo saved >> "$U/starts"; exit 0' TERM; : > "$U/ready"; while :; do /bin/sleep 0.03; done;;
esac
exit "\${code:-12}"
X
}
on() { # turns it on: the job runs until it ends, and then Amazon's screens go on
    rm -rf "$U/tmp"; mkdir "$U/tmp"; : > "$U/calls"
    PATH="$T/bin:$OLD" sh -e "$U/job"
    [ $? -eq 0 ] || { echo "the job failed"; ok=0; }
    # On a busy computer the pretend programs take a moment to go away.
    tries=0
    while ls "$U/tmp" | grep -q -e com.lab126 -e '^vid.pid$' && [ $tries -lt 60 ]; do /bin/sleep 0.05; tries=$((tries + 1)); done
    [ $tries -lt 60 ] || { echo "something was left behind"; ok=0; }
}
is() { [ "$2" = "$3" ] || { echo "$1: \"$2\" and not \"$3\""; ok=0; }; }
starts() { is starts "$(tr -s ' \n' ',' < "$U/starts")" "$1"; }
# Amazon's screens must not start when the Kindle goes down, and otherwise have to.
amazon() { is "Amazon's screens" "$(grep -c 'initctl stop --no-wait x' "$U/calls")" "$([ "$1" = start ] && echo 0 || echo 1)"; }
log() { grep -q "$1" "$U/vid/vid-log.txt" || { echo "not in the log: $1"; ok=0; }; }
no() { [ ! -e "$U/$1" ] || { echo "$1 is there"; ok=0; }; }
there() { [ -e "$U/$1" ] || { echo "$1 is missing"; ok=0; }; }
end() {
    if [ $ok = 1 ]; then echo "ok    $SHELL_NAME $what"; else echo "FAIL  $SHELL_NAME $what"; cat "$U/calls" "$U/vid/vid-log.txt"; bad=1; fi
}
# The first picture after the Kindle is turned on, chosen as Amazon's f_display does.
# Nothing goes on after one that cannot be drawn.
first() {
    seen=amazon
    for end in png raw.gz raw; do [ ! -e "$U/var/eink/images/splash.$end" ] || seen=$end; done
    [ $seen != png ] || PATH="$T/bin:$OLD" eips -f -g "$U/var/eink/images/splash.png" || { echo "the Kindle would hang"; ok=0; }
    is "first picture" $seen "$1"
}
ours() { cmp -s "$U/vid/vid-boot/vid-boot.png" "$U/var/eink/images/splash.png" || { echo "vid's picture is not there"; ok=0; }; }
# How often the whole picture was drawn since it was turned on, and what was said.
drew() { is "whole pictures" "$(grep -c 'eips -f -g .*/vid-boot.png' "$U/calls")" "$1"; }
told() { is said "$(sed -n 's/.*vid-say-\(.*\).png/\1/p' "$U/calls" | tr '\n' ',')" "$1"; ! grep -q 'eips 2 2' "$U/calls" || { echo "words without the picture"; ok=0; }; }
pictures() { mkdir -p "$U/vid/vid-boot"; cp vid-device/vid-boot/*.png "$U/vid/vid-boot/"; }
# The flash memory: the file system with the very first picture, as far as vid looks at it.
flash() {
    mkdir -p "$U/dev"; F="$U/dev/mmcblk0"; : > "$U/mounts"; : > "$U/caches"
    head -c 27648 /dev/urandom > "$U/amazon"
    { head -c 32768000 /dev/zero; head -c 200000 /dev/urandom; } > "$F"
    write() { dd of="$F" bs=1 seek="$1" conv=notrunc 2>/dev/null; }
    dd if="$U/amazon" of="$F" bs=512 seek=64044 conv=notrunc 2>/dev/null
    printf 'SPLASH~1GZ \040\000dKNWpWW\000\000KNWp\301\000\217k\000\000' | write $((63980 * 512 + 192))
    printf '\302\000\000\000\377\377\377\017' | write $((57929 * 512 + 260))
    export VID_DEV="$U/dev" VID_MOUNTS="$U/mounts" VID_CACHES="$U/caches" VID_AMAZON="$(cksum < "$U/amazon")"
    cp vid-device/vid-boot/vid-first.raw.gz "$U/vid/vid-boot/"; cp "$F" "$U/before"
}
# Whose the very first picture is, and that nothing around it has changed.
very_first() {
    now=other; dd if="$F" of="$U/now" bs=512 skip=64044 count=54 2>/dev/null
    cmp -s "$U/now" "$U/amazon" && now=amazon
    head -c 27535 "$U/now" | cmp -s - "$U/vid/vid-boot/vid-first.raw.gz" && now=vid
    is "very first picture" $now "$1"
    dd if="$U/now" of="$U/before" bs=512 seek=64044 conv=notrunc 2>/dev/null
    cmp -s "$F" "$U/before" || { echo "something else was written"; ok=0; }
}
flash_done() { unset VID_DEV VID_MOUNTS VID_CACHES VID_AMAZON; }
by_hand() { said=$(PATH="$T/bin:$OLD" sh "$U/vid/vid-first.sh" "$@"); how=$?; }
install() { said=$(PATH="$T/bin:$OLD" sh "$U/vid/vid-install.sh" "$1"); how=$?; }

all() {
    new usual 'well12 well11 12'
    on; starts new,; amazon wait; there var/vid/good; no var/vid/starting
    ! grep -qE '^stop ' "$U/calls" || { echo "it stopped what never ran"; ok=0; }
    grep -q 'flStartup 1' "$U/calls" && grep -q 'lua com.lab126.kaf FrameworkStarted' "$U/calls" || { echo "the light or the drive"; ok=0; }
    on; starts new,new,; is restart "$(grep -c 'shutdown -r now' "$U/calls")" 1
    end
    new own-picture 'well12 well12 well12 well12'; pictures; first amazon
    on; starts new,; drew 1; told ''; first png; log "starts with vid's picture"
    # From now on it is there before vid is, but vid draws it all the same.
    on; starts new,new,; drew 1; told ''; first png; log "drew vid's picture for the start, which was in its place too"
    # A new one takes its place.
    cp vid-device/vid-boot/vid-say-stopped.png "$U/vid/vid-boot/vid-boot.png"
    on; drew 1; first png; cmp -s "$U/vid/vid-boot/vid-boot.png" "$U/var/eink/images/splash.png" || { echo "still the old one"; ok=0; }
    : > "$U/starts"; echo '1 1 1' | tr ' ' '\n' > "$U/codes"; on; told stopped,
    install off; first amazon; no var/eink/images/splash.png; no var/vid/picture; no var/vid/boot; end
    # One that cannot be drawn never gets to where the start would need it.
    new broken-picture 'well12 well12 well12'; pictures; echo broken > "$U/vid/vid-boot/vid-boot.png"
    on; starts new,; amazon wait; first amazon; no var/eink; grep -q 'eips 2 20 vid is starting' "$U/calls" || ok=0
    pictures; on; first png
    echo broken > "$U/vid/vid-boot/vid-boot.png"; on; starts new,new,new,; first png; end
    # As on a Kindle where a language was chosen: the folder is a link to pictures
    # that Amazon made, and those that need no words are links to its own.
    new language-chosen 'well12 well12 well12'; pictures; its="$U/var/blanket/low_level_screens/images"; mkdir -p "$its" "$U/var/eink" "$U/opt"
    echo PNG amazon > "$U/opt/splash.png"; echo PNG words > "$its/critbatt.png"
    ln -s "$U/opt/splash.png" "$its/splash.png"; ln -s "$its" "$U/var/eink/images"
    on; drew 1; first png; log "from now on the Kindle starts with vid's picture"; ours
    on; drew 1; ours; log "drew vid's picture for the start"
    grep -q amazon "$U/opt/splash.png" || { echo "Amazon's own file was changed"; ok=0; }
    there var/eink/images/critbatt.png
    # Amazon makes them anew when another language is chosen.
    echo PNG again > "$its/splash.png"; on; ours
    install off; [ -L "$its/splash.png" ] && grep -q amazon "$its/splash.png" || { echo "Amazon's did not come back"; ok=0; }
    there var/eink/images/critbatt.png; no var/vid/theirs; no var/eink/images/splash.new; end
    # The kinds that would be shown before vid's.
    new other-kinds 'well12 well12'; pictures; mkdir -p "$U/var/eink/images"; echo x > "$U/var/eink/images/splash.raw"; echo y > "$U/var/eink/images/splash.raw.gz"
    on; first png; ours; on; ours; install off; first raw; there var/eink/images/splash.raw.gz; no var/eink/images/splash.png; end
    new link-to-nowhere 12; pictures; mkdir -p "$U/var/eink"; ln -s "$U/gone" "$U/var/eink/images"; on; ours; end
    new no-place 12; pictures; echo x > "$U/var/eink"; on; starts new,; log 'could not be put in place'; end
    new picture-while-lent 'well12 well12'; pictures; on
    ( PATH="$T/bin:$OLD" lend ); on; starts new,new,; drew 2; told drive,; log 'the drive is back'; end
    new picture-not-by-itself 12; pictures; rm "$U/var/vid/on"; on; first amazon; end
    new very-first 'wait'; pictures; flash; very_first amazon
    ( tries=0; until [ -e "$U/var/vid/first" ] && cmp -s "$U/var/vid/theirs-first" "$U/amazon" || [ $tries -gt 200 ]; do /bin/sleep 0.05; tries=$((tries + 1)); done; /bin/sleep 0.5; kill "$(cat "$U/tmp/vid.pid")" ) &
    on; very_first vid; log "from now on the very first picture is vid's"
    is caches "$(cat "$U/caches")" 3
    # Nothing is written when it is there already, whatever the battery says.
    BATTERY=10; by_hand on "$U/vid/vid-boot/vid-first.raw.gz"; is again "$how$said" 0; BATTERY=80
    install off; very_first amazon; no var/vid/first; no var/vid/theirs-first; grep -q "picture is Amazon's again" "$U/var/vid/late" || ok=0
    flash_done; end
    # Whatever is not as expected: nothing at all is written.
    new very-first-careful 12; pictures; flash; its="$U/vid/vid-boot/vid-first.raw.gz"; cp "$its" "$U/good"
    refuses() { by_hand on "$its"; is "$1" $how 1; echo "$said" | grep -q "$1" || { echo "said: $said"; ok=0; }; cmp -s "$F" "$U/before" || { echo "written: $1"; ok=0; }; }
    BATTERY=49; refuses 'battery is below'; BATTERY=80
    echo '/dev/loop/1 /mnt/wfm vfat rw 0 0' > "$U/mounts"; refuses "using its place"; : > "$U/mounts"
    head -c 27000 "$U/good" > "$its"; refuses "not a picture"
    head -c 27535 /dev/urandom > "$its"; refuses "not a picture"; cp "$U/good" "$its"
    printf X | write $((64050 * 512)); cp "$F" "$U/before"; refuses "not one that is known"
    dd if="$U/amazon" of="$F" bs=512 seek=64044 conv=notrunc 2>/dev/null
    printf '\303' | write $((57929 * 512 + 260)); cp "$F" "$U/before"; refuses "not where it was"
    printf '\302' | write $((57929 * 512 + 260)); printf '\300' | write $((63980 * 512 + 218)); cp "$F" "$U/before"; refuses "not where it was"
    printf '\301' | write $((63980 * 512 + 218)); cp "$F" "$U/before"
    chmod 444 "$F"; refuses "could not be written"; chmod 644 "$F"; there var/vid/first-failed
    by_hand on "$its"; is "only once" "$how$said" 1; very_first amazon
    rm "$U/var/vid/first-failed"; by_hand on "$its"; is "at last" $how 0; very_first vid
    # Another one takes its place, and Amazon's is still kept.
    head -c 27000 /dev/urandom | gzip -c1 > "$its"; size=$(wc -c < "$its"); head -c $((27000 - size + 27535)) /dev/urandom | gzip -c1 > "$its"
    is "its size" "$(wc -c < "$its" | tr -d ' ')" 27535; by_hand on "$its"; is another $how 0; very_first vid
    by_hand off; is off $how 0; very_first amazon; flash_done; end
    # Something is looked for: once, only reading, and vid starts all the same.
    new look 'well12 well12'; pictures; cp vid-device/vid-look.sh "$U/vid/"; mkdir "$U/dev"; export VID_DEV="$U/dev"
    head -c 100000 /dev/urandom > "$U/dev/fb0"
    { head -c 266240 /dev/zero; printf '\047\005\031\126kernel'; } > "$U/dev/mmcblk0"
    before=$(cksum < "$U/dev/mmcblk0"); on; starts new,; tries=0
    while [ -e "$U/vid/vid-look.sh" ] && [ $tries -lt 60 ]; do /bin/sleep 0.05; tries=$((tries + 1)); done
    no vid/vid-look.sh; grep -q '^complete' "$U/vid/vid-look/facts.txt" || { echo "it did not look"; ok=0; }
    gzip -dc "$U/vid/vid-look/screen.gz" | cmp -s - "$U/dev/fb0" || { echo "not what was on the screen"; ok=0; }
    gzip -dc "$U/vid/vid-look/kernel.gz" | grep -q kernel || { echo "no kernel"; ok=0; }
    is "flash memory" "$(cksum < "$U/dev/mmcblk0")" "$before"
    on; starts new,new,; unset VID_DEV; end
    new told-to-stop wait
    ( tries=0; while [ ! -e "$U/ready" ] && [ $tries -lt 200 ]; do /bin/sleep 0.05; tries=$((tries + 1)); done; kill "$(cat "$U/tmp/vid.pid")" ) &
    on; starts new,saved,; amazon wait; end
    new hung-or-lost-power 'well12 12'
    echo any > "$U/var/vid/starting"
    on; starts ''; amazon start; log 'did not run well'
    # It stays like that until vid has run well from the library.
    on; starts ''; amazon start
    mv "$U/var/vid/starting" "$U/var/vid/good"
    on; starts new,; end
    new new-version-hangs 'well12'
    program old > "$U/vid/vid-kindle.before"; chmod +x "$U/vid/vid-kindle.before"; echo any > "$U/var/vid/good"; echo 1 > "$U/var/vid/starting"
    on; starts old,; amazon wait; log 'back to the one before'; there vid/vid-kindle.bad; end
    new new-version-crashes '1 139 1 well12'
    program old > "$U/vid/vid-kindle.before"; chmod +x "$U/vid/vid-kindle.before"; echo any > "$U/var/vid/good"
    on; starts new,new,again,new,old,; no var/vid/amazon; there var/vid/good; end
    new good-version-with-one-before 'well1 1 1 12'
    program old > "$U/vid/vid-kindle.before"; echo any > "$U/var/vid/good"
    on; starts new,new,again,new,; there var/vid/amazon; there vid/vid-kindle.before; end
    new keeps-crashing '1 1 1 well12'
    on; starts new,new,again,new,; is restart "$(grep -c 'shutdown -r now' "$U/calls")" 1; amazon wait; there var/vid/amazon
    on; starts new,new,again,new,; amazon start; no var/vid/amazon; log 'this once'
    on; starts new,new,again,new,new,; end
    new off-file 12; : > "$U/vid-off.txt"; on; starts ''; amazon start; rm "$U/vid-off.txt"; on; starts new,; end
    new not-wanted 12; rm "$U/var/vid/on"; on; starts ''; amazon start; end
    new no-drive 12; rm -r "$U/documents"; on 2> /dev/null; starts ''; amazon start; mkdir "$U/documents"; end
    # The cable was in when the Kindle was turned on.
    new lent-while-starting 'well12'; : > "$U/take"
    on; starts new,; amazon wait; no var/vid/amazon; log 'a computer gets the drive'; log 'the drive is back'; end
    new lent-at-once 'well12'; cp vid-device/vid.sh "$U/var/vid/vid.sh"; ( PATH="$T/bin:$OLD" lend )
    on; starts new,; amazon wait; log 'the drive is back'; end
    new lent-soon 'well12'; echo 2 > "$U/drive-state"
    ( /bin/sleep 0.5; PATH="$T/bin:$OLD" lend ) & on; starts new,; log 'the drive is back'; wait; end
    new lent-again-and-again 'take take take take well12'
    on; starts new,new,again,new,again,new,again,new,again,; amazon wait; no var/vid/amazon; end
    new lent-to-turn-it-off 12; cp vid-device/vid.sh "$U/var/vid/vid.sh"; ( PATH="$T/bin:$OLD" lend ); : > "$U/away/../vid-off.txt"
    on; starts ''; amazon start; end
    new lent-and-shut-down 12; cp vid-device/vid.sh "$U/var/vid/vid.sh"; ( LENT=3; export LENT; PATH="$T/bin:$OLD" lend )
    ( /bin/sleep 0.5; kill "$(cat "$U/tmp/vid.pid")" ) & on; starts ''; amazon wait; wait; /bin/sleep 3; end
    new only-once '12 12'; on
    # Amazon's screens may be started again later. That is not a new start.
    PATH="$T/bin:$OLD" sh -e "$U/job" || ok=0
    starts new,; end
    new no-program 12; rm "$U/vid/vid-kindle"; on; starts ''; there var/vid/amazon; on; amazon start; end

    new install 12; rm "$U/var/vid/on"; : > "$U/var/vid/starting"
    install on; is "how it went" "$how $said" '0 vid now starts when the Kindle is turned on.'
    cmp -s vid-device/vid.conf "$U/etc/upstart/vid.conf" || ok=0
    there var/vid/on; no var/vid/starting; no etc/upstart/vid.new
    is mounts "$(grep mount "$U/calls" | tr '\n' ',')" 'mount -o remount,rw /,mount -o remount,ro /,'
    : > "$U/calls"; install on; is "how again" $how 0; ! grep -q mount "$U/calls" || { echo "written again"; ok=0; }
    install off; is "how it went off" $how 0; no etc/upstart/vid.conf; no var/vid/on
    is "last mount" "$(grep mount "$U/calls" | tail -n 1)" 'mount -o remount,ro /'
    end
    new install-low-battery 12; rm "$U/var/vid/on"; BATTERY=49; install on; is how $how 1; no etc/upstart/vid.conf; no var/vid/on; ! grep -q mount "$U/calls" || ok=0; end
    new install-other-system 12; rm "$U/var/vid/on"; echo 'Kindle 5.17.0' > "$U/etc/prettyversion.txt"; install on; is how $how 1; no etc/upstart/vid.conf; ! grep -q mount "$U/calls" || ok=0; end
    new install-not-understood 12; rm "$U/var/vid/on"; : > "$U/deaf"; install on; is how $how 1; no etc/upstart/vid.conf; no var/vid/on
    is "last mount" "$(grep mount "$U/calls" | tail -n 1)" 'mount -o remount,ro /'; end
    new off-from-library 12; install on; PATH="$T/bin:$OLD" sh vid-device/vid-off.sh; no etc/upstart/vid.conf; grep -q "eips 2 20 Amazon" "$U/calls" || ok=0; end
}
one() { # a shell to use everywhere
    SHELL_NAME=$1
    printf '#!/bin/sh\nexec %s "$@"\n' "$2" > "$T/bin/the-sh"; chmod +x "$T/bin/the-sh"
    all
}
case $1 in dash) one dash /bin/dash;; *) one bash '/bin/bash --posix';; esac
exit $bad
