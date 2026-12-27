#!/bin/sh
# Name: vid tailscale
# Author: vid
# DontUseFBInk
# Tests whether Tailscale starts on this Kindle, how much memory it takes and
# whether it stops cleanly. It signs in to nothing and installs nothing: when
# the test ends, only its own folder with the report is left.
D=${VID_US:-/mnt/us}/vid-tailscale
PROC=${VID_PROC:-/proc}
T=${VID_TMP:-/tmp}/vid-tailscale
LOG=$D/log.txt
OWN=$D/tailscale-log.txt
SOCK=$T/socket
cd / || exit 1

say() { eips 2 2 "$1                              " >/dev/null 2>&1; echo "$1" >> "$LOG"; }
note() { echo "$1" >> "$LOG"; }
fail() { say "vid tailscale: $1. Connect USB."; exit 1; }

# A second tap on the icon must not start a second test.
mkdir "$T" 2>/dev/null || { [ -f "$T/pid" ] && kill -0 "$(cat "$T/pid")" 2>/dev/null && exit 0; mkdir -p "$T"; }
echo $$ > "$T/pid"
child=''
tidy() {
    [ -n "$child" ] && kill -9 "$child" 2>/dev/null
    rm -f "$T/pid" "$SOCK" "$T/answer" "$T/late"
    rm -rf "$T"
    sync
}
trap tidy EXIT
trap 'exit 1' TERM INT HUP

mkdir -p "$D" || exit 1
: > "$LOG"
for program in tailscaled tailscale; do
    [ -f "$D/$program" ] || fail "$program is missing"
done

# Hundredths of a second since the Kindle started.
now() { awk '{print int($1 * 100)}' "$PROC/uptime"; }
free_memory() { awk '/^(MemFree|Buffers|Cached):/ {n += $2} END {print n}' "$PROC/meminfo"; }
alive() { kill -0 "$child" 2>/dev/null; }
# Runs a command, but never for longer than the given number of seconds.
within() {
    most=$1; shift
    "$@" > "$T/answer" 2>&1 &
    asked=$!
    ( sleep "$most"; kill -9 "$asked" 2>/dev/null ) >/dev/null 2>&1 &
    late=$!
    wait "$asked"; result=$?
    kill "$late" 2>/dev/null
    return $result
}

say "vid tailscale: testing, about a minute"
note "kernel: $(uname -r)"
within 20 "$D/tailscale" version
note "tailscale version: exit code $?, $(head -n 1 "$T/answer")"
before=$(free_memory)
note "memory free before: $before KB"

# HOME and the state are in memory, so nothing about the network is kept.
begun=$(now)
HOME=$T TS_NO_LOGS_NO_SUPPORT=true "$D/tailscaled" --tun=userspace-networking --state=mem: --statedir="$T" \
    --socket="$SOCK" --port=0 --no-logs-no-support \
    --socks5-server=localhost:1055 --outbound-http-proxy-listen=localhost:1055 > "$OWN" 2>&1 &
child=$!

# It is up when it answers. Signed out is the right answer here.
state=''
while alive && [ $(($(now) - begun)) -lt 4000 ]; do
    within 10 "$D/tailscale" --socket="$SOCK" status --json
    state=$(sed -n 's/.*"BackendState": *"\([A-Za-z]*\)".*/\1/p' "$T/answer" | head -n 1)
    [ -n "$state" ] && [ "$state" != NoState ] && break
    sleep 1
done
if ! alive; then
    wait "$child"; code=$?; child=''
    note "tailscaled stopped by itself with $code"
    fail "it does NOT start here"
fi
[ -n "$state" ] || fail "it started but never answered"
note "answered after $((($(now) - begun) * 10)) ms, state $state"

# 041F is port 1055, 0A means listening.
if cat "$PROC/net/tcp" "$PROC/net/tcp6" 2>/dev/null | grep -qi ':041F [0-9A-F:]* 0A'; then door=open; else door=closed; fi
note "door at localhost:1055: $door"

# What it costs when it has nothing to do.
ticks() { awk '{print $14 + $15}' "$PROC/$child/stat"; }
sleep 5
first=$(ticks); sleep 10; second=$(ticks)
note "work while idle: $((second - first)) hundredths of a second in 10 seconds"
grep -E '^(VmHWM|VmRSS|VmData|Threads):' "$PROC/$child/status" >> "$LOG"
note "its own memory: $(awk '/^Private_Dirty:/ {n += $2} END {print n + 0}' "$PROC/$child/smaps") KB"
note "memory free while running: $(free_memory) KB"

# Can it reach Tailscale's servers? Only says something when Wi-Fi is on.
say "vid tailscale: trying the network"
within 25 "$D/tailscale" --socket="$SOCK" netcheck
note "network check: exit code $?"
# The Kindle's own address on the internet has no place in a report.
grep -E 'UDP:|Nearest DERP:|error|x509|certificate|failed' "$T/answer" |
    sed 's/[0-9]\{1,3\}\(\.[0-9]\{1,3\}\)\{3\}\(:[0-9]*\)*/(address)/g' | head -n 8 >> "$LOG"

begun=$(now)
kill "$child"
while alive && [ $(($(now) - begun)) -lt 1500 ]; do sleep 1; done
if alive; then stopped="had to be forced"; kill -9 "$child"; else stopped="stopped by itself within $((($(now) - begun) / 100 + 1)) s"; fi
wait "$child" 2>/dev/null
child=''
note "$stopped"
note "memory free after: $(free_memory) KB"

if [ $door = open ] && [ "$stopped" != "had to be forced" ]; then say "vid tailscale: PASSED. Connect USB."
else fail "it starts, but with problems"; fi
