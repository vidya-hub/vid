#!/bin/sh
# Makes the two files of an update from a program, signed with the maker's key:
#   vid-sign.sh <program> <version> <key> <folder for the files> [what is new]...
# vid-crates/vid-sync/src/update.rs reads them.
set -e
[ $# -ge 4 ] || { echo "vid-sign.sh <program> <version> <key> <folder> [what is new]..." >&2; exit 2; }
program=$1 version=$2 key=$3 out=$4
shift 4
mkdir -p "$out"
proof() { echo "$(wc -c < "$1" | tr -d ' ') $(shasum -a 256 "$1" | cut -d' ' -f1)"; }
gzip -9nc "$program" > "$out/vid-kindle.gz"
{
    echo "vid update 1"
    echo "version $version"
    echo "program $(proof "$program")"
    echo "packed $(proof "$out/vid-kindle.gz")"
    for new; do printf 'new %s\n' "$(printf %s "$new" | tr '\n' ' ')"; done
} > "$out/vid-said"
signature=$(openssl dgst -sha256 -sign "$key" "$out/vid-said" | od -An -v -tx1 | tr -d ' \n')
[ -n "$signature" ]
{ cat "$out/vid-said"; echo "signature $signature"; } > "$out/vid-update.txt"
rm -f "$out/vid-said"
