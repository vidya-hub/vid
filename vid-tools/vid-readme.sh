#!/bin/sh
# Brings the page people see at the place of the updates up to date, with its pictures.
# With --try it only says what would change.
set -e
cd "$(dirname "$0")/.."
REPO=$(sed -n 's|^pub const UPDATES: &str = "https://github.com/\(.*\)/releases";|\1|p' vid-crates/vid-kindle/src/lib.rs)
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
sh vid-tools/vid-news.sh readme > "$T/README.md"
version=$(sh vid-tools/vid-news.sh version)
name=${REPO%/*}
# What is there now, as "sum path". An empty answer is a page without pictures.
{
    gh api "repos/$REPO/contents" -q '.[] | "\(.sha) \(.path)"'
    gh api "repos/$REPO/contents/vid-pictures" -q '.[] | "\(.sha) \(.path)"' 2> "$T/error" || grep -q 'HTTP 404' "$T/error"
} | grep -E '^[0-9a-f]{40} ' > "$T/there"

changed=''
bring() {
    old=$(awk -v path="$2" '$2 == path { print $1 }' "$T/there")
    [ "$old" != "$(git hash-object --no-filters "$1")" ] || return 0
    changed=1
    if [ -n "$try" ]; then echo "would change: $2"; return 0; fi
    # In a file, because a picture is too long for a command line.
    {
        printf '{"message":"vid %s","author":{"name":"%s","email":"%s"},"committer":{"name":"%s","email":"%s"},' "$version" "$name" "$mail" "$name" "$mail"
        [ -z "$old" ] || printf '"sha":"%s",' "$old"
        printf '"content":"%s"}' "$(openssl base64 -A < "$1")"
    } > "$T/send"
    gh api -X PUT "repos/$REPO/contents/$2" --input "$T/send" -q .commit.html_url
}
try=''
if [ "$1" = --try ]; then try=1
else
    # It must not name a version that nobody can have yet.
    gh release view "v$version" -R "$REPO" > /dev/null || { echo "$version is not out" >&2; exit 1; }
    mail=$(gh api "users/$name" -q '"\(.id)+\(.login)@users.noreply.github.com"')
fi
# The pictures first, so that the page never names one that is not there.
for picture in $(grep -oE 'vid-pictures/[a-z0-9-]+\.(png|gif)' "$T/README.md" | sort -u); do bring "vid-docs/$picture" "$picture"; done
bring "$T/README.md" README.md
[ -n "$changed" ] || echo "the page is up to date"
