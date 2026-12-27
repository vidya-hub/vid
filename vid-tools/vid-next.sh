#!/bin/sh
# Writes down the next version and what it brings:
#   vid-tools/vid-next.sh 1.0.2 "Books open faster" "The clock is right"
# After that, vid-tools/vid-rollout.sh publishes it.
# Repairs count up the last number, new things the middle one, another vid the first.
set -e
cd "$(dirname "$0")/.."
[ $# -ge 2 ] || { sed -n '2,5p' "$0" >&2; exit 2; }
version=$1; shift
echo "$version" | grep -qE '^[0-9]+\.[0-9]+\.[0-9]+$' || { echo "vid-next: a version is three numbers, such as 1.0.2" >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "vid-next: commit the changes first" >&2; exit 1; }
put() { cat > "$1.new" && mv -f "$1.new" "$1"; }
undo() { git checkout -q -- vid-docs/vid-news.md Cargo.toml Cargo.lock; }
trap 'undo' EXIT
{
    sed '/^## /,$d' vid-docs/vid-news.md
    printf '## %s\n\n' "$version"
    for new; do printf -- '- %s\n' "$new"; done
    echo
    sed -n '/^## /,$p' vid-docs/vid-news.md
} | put vid-docs/vid-news.md
sed "/^\[workspace.package\]/,/^\$/s/^version = .*/version = \"$version\"/" Cargo.toml | put Cargo.toml
vid-tools/vid-cargo update -q --workspace --offline
sh vid-tools/vid-news.sh check
git commit -qam "Version $version"
trap - EXIT
echo "vid $version is written down. vid-tools/vid-rollout.sh gives it out."
