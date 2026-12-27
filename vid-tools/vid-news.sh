#!/bin/sh
# Reads vid-docs/vid-news.md, where every version and what it brings is written down.
#   vid-news.sh version       the one at the top
#   vid-news.sh new <version> what it brings, one thing in each line
#   vid-news.sh check         whether it can go out like that
#   vid-news.sh readme        the page people see on GitHub
cd "$(dirname "$0")/.." || exit 1
NEWS=vid-docs/vid-news.md
fail() { echo "vid-news: $1" >&2; exit 1; }
versions() { sed -n 's/^## //p' "$NEWS"; }
new() { awk -v v="## $1" '/^## /{ on = ($0 == v); next } on && sub(/^- /, "")' "$NEWS"; }
case $1 in
version) versions | head -1 ;;
new) new "$2" ;;
check)
    version=$(versions | head -1)
    echo "$version" | grep -qE '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$' || fail "a version is three numbers, such as 1.0.2, not \"$version\""
    [ "$(versions | sort -t. -k1,1nr -k2,2nr -k3,3nr | uniq)" = "$(versions)" ] || fail "the versions are not in their order, the newest first"
    grep -qx "version = \"$version\"" Cargo.toml || fail "Cargo.toml has another version than $version"
    many=$(new "$version" | grep -c .)
    [ "$many" -ge 1 ] && [ "$many" -le 6 ] || fail "$version has $many new things, and vid shows one to six"
    long=$(new "$version" | awk 'length($0) > 85')
    [ -z "$long" ] || fail "too long for the Kindle (85 letters): $long"
    ;;
readme)
    # vid-docs/vid-page.md, with the versions and the tour from README.md in their places.
    version=$(versions | head -1)
    while IFS= read -r line; do
        case $line in
        @TOUR@) sed -n '/^<!-- tour/,/^<!-- end of the tour/{ /^<!--/d; s|"vid-docs/vid-pictures/|"vid-pictures/|; p; }' README.md ;;
        @NEW@) new "$version" | sed 's/^/- /' ;;
        @BEFORE@)
            [ "$(versions | grep -c .)" -gt 1 ] || continue
            printf '## Earlier versions\n'
            versions | sed 1d | while read -r old; do
                printf '\n**[%s](https://github.com/vidya-hub/vid-updates/releases/tag/v%s)**\n\n' "$old" "$old"
                new "$old" | sed 's/^/- /'
            done ;;
        *) printf '%s\n' "$line" | sed "s/@VERSION@/$version/g" ;;
        esac
    done < vid-docs/vid-page.md
    ;;
*) sed -n '2,6p' "$0" >&2; exit 2 ;;
esac
