#!/bin/sh
# Runs vid-device/vid-tailscale.sh on the Mac against a pretend Kindle and a
# pretend Tailscale. The cases run at the same time.
cd "$(dirname "$0")/.." || exit 1
R=$(pwd)
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
mkdir -p "$W/bin"
printf '#!/bin/sh\necho "$3" >> "$SHOWN"\n' > "$W/bin/eips"
chmod +x "$W/bin/eips"
try() { # name, how it behaves, expected exit code, expected text
    U="$W/$1"; P="$U/proc"; mkdir -p "$U/vid-tailscale" "$U/tmp" "$P/net"
    printf 'MemTotal: 500 kB\nMemFree: 100 kB\nBuffers: 10 kB\nCached: 20 kB\n' > "$P/meminfo"
    cat > "$U/vid-tailscale/tailscaled" <<F
#!/bin/sh
echo "\$*" > "$U/asked"
[ $2 = broken ] && { echo "runtime: epollcreate failed with 38"; exit 2; }
[ $2 = stubborn ] && trap '' TERM
mkdir -p "$P/\$\$"
echo "1 (tailscaled) S 1 1 1 0 0 0 0 0 0 0 30 12 0 0" > "$P/\$\$/stat"
printf 'VmHWM: 60000 kB\nVmRSS: 50000 kB\nThreads: 9\n' > "$P/\$\$/status"
printf 'Private_Dirty: 10 kB\nPrivate_Dirty: 32 kB\n' > "$P/\$\$/smaps"
[ $2 = closed ] || echo " 0: 0100007F:041F 00000000:0000 0A" > "$P/net/tcp"
touch "$U/up"
while :; do sleep 0.2; done
F
    cat > "$U/vid-tailscale/tailscale" <<F
#!/bin/sh
case "\$*" in
    version) echo 1.106.6 ;;
    *status*) [ $2 = silent ] && sleep 30; [ -f "$U/up" ] && echo '  "BackendState": "NeedsLogin",' ;;
    *netcheck*) echo '	* UDP: true'; echo '	* IPv4: yes, 203.0.113.7:41641'; echo '	* Nearest DERP: failed at 203.0.113.7:443' ;;
esac
F
    chmod +x "$U"/vid-tailscale/tailscale*
    [ "$2" = missing ] && rm "$U/vid-tailscale/tailscaled"
    # A clock like the Kindle's.
    ( while [ -d "$P" ] && [ ! -f "$U/done" ]; do perl -MTime::HiRes=time -e 'printf "%.2f 1\n", time - 1.7e9' > "$P/up.new"; mv "$P/up.new" "$P/uptime"; sleep 0.2; done ) &
    sleep 0.5
    SHOWN="$U/shown" PATH="$W/bin:$PATH" VID_US="$U" VID_PROC="$P" VID_TMP="$U/tmp" ${SHELL_USED:-dash} "$R/vid-device/vid-tailscale.sh"; rc=$?
    touch "$U/done"
    ok=1; L="$U/vid-tailscale/log.txt"
    [ $rc -eq "$3" ] && grep -q "$4" "$L" && tail -n 1 "$U/shown" | grep -q "$4" || ok=0
    # Nothing left running or in memory, and no address in the report.
    [ -z "$(ls "$U/tmp")" ] && ! pgrep -f "$U/vid-tailscale/tailscale" >/dev/null && ! grep -q '203\.0' "$L" || ok=0
    [ "$1" != healthy ] || { grep -q 'Private\|its own memory: 42 KB' "$L" && grep -q -- '--state=mem:' "$U/asked"; } || ok=0
    if [ $ok = 1 ]; then echo "ok    $1"; else echo "FAIL  $1 (exit $rc)"; cat "$L" "$U/shown"; ls "$U/tmp"; touch "$W/bad"; fi
    [ "$1" = healthy ] && sed 's/^/      /' "$L"
}
try healthy fine 0 PASSED &
try does-not-start broken 1 'does NOT start' &
try will-not-stop stubborn 1 'starts, but with problems' &
try no-door closed 1 'starts, but with problems' &
try never-answers silent 1 'never answered' &
try program-missing missing 1 'tailscaled is missing' &
wait
[ ! -e "$W/bad" ]
