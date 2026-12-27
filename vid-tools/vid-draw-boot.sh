#!/bin/sh
# Draws the pictures for the start into vid-device/vid-boot, with the picture that
# is asked for: 1 the name, 2 a book, 3 leaves. Needs Python with Pillow.
set -e
cd "$(dirname "$0")/.."
which=${1:-1}
new=$(mktemp -d); trap 'rm -rf "$new"' EXIT
vid-tools/vid-cargo run -q --release -p vid --example vid-boot-pictures "$new"
mkdir -p vid-device/vid-boot
# The same kind of file as the Kindle's own: 8 bits of grey, not interlaced.
python3 -I - "$new" "$which" <<'P'
import glob, os, sys
from PIL import Image
new, which = sys.argv[1:]
def save(name, to): Image.open(f"{new}/{name}.pgm").convert("L").save(f"vid-device/vid-boot/{to}.png", optimize=True)
save(f"vid-boot-{which}", "vid-boot")
for said in glob.glob(f"{new}/vid-say-*.pgm"):
    name = os.path.basename(said)[:-4]
    save(name, name)
P
python3 -I vid-tools/vid-draw-first.py vid-device/vid-boot
ls -l vid-device/vid-boot
