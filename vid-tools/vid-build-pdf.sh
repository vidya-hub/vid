#!/bin/sh
# Builds vidpdf, vid's book engine (based on MuPDF), for the Mac, for Linux or for the Kindle: vid-build-pdf.sh mac|linux|kindle
# EPUB, PDF, MOBI, FB2, CBZ and text only. No scripting, OCR or CJK fonts.
set -e
root=$(cd "$(dirname "$0")/.." && pwd)
out=$root/vid-target/vidpdf/$1
mkdir -p "$out"
# Add our changes to the engine, once.
for change in "$root"/vid-patches/*.patch; do
    if ! patch -d "$root/vid-downloads/vidpdf" -p1 -R -s -f --dry-run < "$change" > /dev/null 2>&1; then
        patch -d "$root/vid-downloads/vidpdf" -p1 -N < "$change"
    fi
done
flags="-DTOFU_CJK -DTOFU_EMOJI -DTOFU_HISTORIC -DTOFU_SYMBOL -DFZ_ENABLE_JS=0 -DFZ_ENABLE_ICC=0 -DFZ_ENABLE_XPS=0 -DFZ_ENABLE_OFFICE=0 -DFZ_ENABLE_DOCX_OUTPUT=0 -DFZ_ENABLE_ODT_OUTPUT=0 -DFZ_ENABLE_OCR_OUTPUT=0"
set -- "$1" build=release shared=no HAVE_X11=no HAVE_GLUT=no HAVE_LIBCRYPTO=no HAVE_OBJCOPY=no mujs=no xps=no OUT="$out" XCFLAGS="$flags" libs
case $1 in
mac | linux) shift; make -C "$root/vid-downloads/vidpdf" -j "${JOBS:-5}" "$@" ;;
kindle)
    shift
    # The engine's makefile wants single programs, so wrap Zig's.
    for tool in cc c++; do
        printf '#!/bin/sh\nexec zig %s -target arm-linux-musleabihf -mcpu=cortex_a9 "$@"\n' $tool > "$out/$tool"
    done
    for tool in ar ranlib; do printf '#!/bin/sh\nexec zig %s "$@"\n' $tool > "$out/$tool"; done
    chmod +x "$out/cc" "$out/c++" "$out/ar" "$out/ranlib"
    make -C "$root/vid-downloads/vidpdf" -j "${JOBS:-5}" OS=Linux CC="$out/cc" CXX="$out/c++" AR="$out/ar" RANLIB="$out/ranlib" "$@" ;;
*) echo "usage: vid-build-pdf.sh mac|linux|kindle" >&2; exit 2 ;;
esac
# Give the finished libraries our name.
cp -f "$out/libmupdf.a" "$out/libvidpdf.a"
cp -f "$out/libmupdf-third.a" "$out/libvidpdf-third.a"
