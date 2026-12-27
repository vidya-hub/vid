"""vid-draw-first.py: makes vid-boot/vid-first.raw.gz from vid-boot/vid-boot.png.

The very first picture: the dots of the screen, 1088 in a row of which 1072 are seen,
packed with gzip. It has to be exactly as long as Amazon's, see vid-first.sh. So as much
as it takes of the top is stored as it is, and the rest is packed."""

import struct
import sys
import zlib

from PIL import Image

LONG, ACROSS, SEEN, DOWN = 27535, 1088, 1072, 1448

folder = sys.argv[1]
picture = Image.open(f"{folder}/vid-boot.png").convert("L")
assert picture.size == (SEEN, DOWN)
seen = picture.tobytes()
dots = b"".join(seen[y * SEEN : (y + 1) * SEEN] + bytes(ACROSS - SEEN) for y in range(DOWN))


def packed(stored):
    rest = zlib.compressobj(9, zlib.DEFLATED, -15)
    top = struct.pack("<BHH", 0, stored, stored ^ 0xFFFF) + dots[:stored]
    body = top + rest.compress(dots[stored:]) + rest.flush()
    head = bytes.fromhex("1f8b0800000000000003")
    return head + body + struct.pack("<II", zlib.crc32(dots), len(dots))


stored = LONG - len(packed(0))
for _ in range(1000):
    file = packed(stored)
    if len(file) == LONG:
        break
    stored += 1 if len(file) < LONG else -1
assert len(file) == LONG and zlib.decompress(file, 31) == dots
with open(f"{folder}/vid-first.raw.gz", "wb") as to:
    to.write(file)
print(f"vid-first.raw.gz: {LONG} bytes, {stored} of them stored")
