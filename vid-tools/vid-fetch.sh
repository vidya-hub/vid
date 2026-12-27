#!/bin/sh
# Brings what vid is built from and tested with, and what is not in the repository:
# the source of the book engine, and the three test books (public domain).
#   vid-fetch.sh engine|books
set -e
cd "$(dirname "$0")/.."
right() { echo "$2  $1" | shasum -a 256 -c - > /dev/null 2>&1; }
case $1 in
engine)
    file=vid-downloads/mupdf-1.28.7-source.tar.gz
    sum=4052527c5064dc15033f8c2d842665afd409be520c9f52945ef703e5dec9d3ea
    [ ! -d vid-downloads/vidpdf ] || exit 0
    mkdir -p vid-downloads
    right "$file" $sum || curl -fsSL --retry 5 -o "$file" "https://mupdf.com/downloads/archive/${file##*/}"
    right "$file" $sum || { echo "this is another file than expected: $file" >&2; exit 1; }
    rm -rf vid-downloads/new && mkdir vid-downloads/new
    tar -xzf "$file" -C vid-downloads/new
    mv vid-downloads/new/mupdf-1.28.7-source vid-downloads/vidpdf
    rmdir vid-downloads/new
    ;;
books)
    mkdir -p vid-testbooks
    while read -r sum name; do
        file=vid-testbooks/$name
        right "$file" "$sum" || gh release download vid-testbooks --clobber -p "$name" -D vid-testbooks
        right "$file" "$sum" || { echo "this is another file than expected: $file" >&2; exit 1; }
    done <<X
01624a022c38c0ef80e1706b4936d677557c0d4259316a0f0a3b8e14a66e1c0a alice-scan.pdf
53edcb835981bf920d193f2201b61ed5bf7e3beebe407051f521945851814bf7 kanyasulkam-telugu.epub
c856e9e16693084763aa3fd68f1b1b6dbc41123db6c1e5bb48af78302f2f921e war-and-peace.epub
X
    ;;
*) sed -n '2,5p' "$0" >&2; exit 2 ;;
esac
