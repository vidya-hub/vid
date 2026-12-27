#!/bin/sh
# Runs vid on this Mac at http://localhost:4710, with the books in vid-testbooks
# and the articles in vid-testarticles, or in other folders:
# vid-try.sh [books folder] [articles folder]
# vid can delete books, so it gets copies of the ones in vid-testbooks. In a folder
# that is named here it deletes the real ones.
set -e
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=vid-target/host CARGO_PROFILE_RELEASE_STRIP=false
vid-tools/vid-cargo build --release --locked -p vid-sim -p vid-hub
mkdir -p vid-out/vid-try
[ -f vid-out/vid-try/vid-hub.txt ] || echo "http://localhost:4780" > vid-out/vid-try/vid-hub.txt
if [ -z "$1" ]; then
    mkdir -p vid-out/vid-try/books
    cp -f vid-testbooks/* vid-out/vid-try/books/
fi
vid-target/host/release/vid-hub "${2:-vid-testarticles}" 127.0.0.1:4780 &
hub=$!
trap 'kill $hub 2>/dev/null' EXIT
trap 'exit 1' INT TERM
vid-target/host/release/vid-sim "${1:-vid-out/vid-try/books}" vid-out/vid-try &
sim=$!
trap 'kill $hub $sim 2>/dev/null' EXIT
wait $sim
