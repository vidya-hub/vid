#!/bin/sh
# Signs a program that was tested and built, and puts it on the page where vid looks
# for updates:
#   vid-publish.sh [--try] <program>
# The version and what is new come from vid-docs/vid-news.md. The key to sign with is
# the file in VID_UPDATE_KEY. With --try a key is made up, and nothing is given out.
set -e
cd "$(dirname "$0")/.."
KEY=${VID_UPDATE_KEY:-$HOME/.config/vid/vid-update-key.pem}
PUBLIC=vid-crates/vid-kindle/src/vid-update-public.txt
PAGE=$(sed -n 's/^pub const UPDATES: &str = "\(.*\)";/\1/p' vid-crates/vid-kindle/src/lib.rs)
REPO=$(echo "$PAGE" | sed 's|https://github.com/||; s|/releases$||')
fail() { echo "vid-publish: $1" >&2; exit 1; }
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
try=''
[ "$1" = --try ] && try=1 && shift
program=$1
[ -f "$program" ] || fail "which program?"
sh vid-tools/vid-news.sh check
version=$(sh vid-tools/vid-news.sh version)

if [ -n "$try" ]; then
    KEY=$T/key PUBLIC=$T/public
    openssl genrsa -out "$KEY" 3072 2> /dev/null
    openssl rsa -in "$KEY" -pubout -out "$PUBLIC" 2> /dev/null
else
    [ -s "$KEY" ] || fail "there is no key to sign with"
    openssl pkey -in "$KEY" -pubout | cmp -s - "$PUBLIC" || fail "this key is not the one that vid trusts"
    gh repo view "$REPO" --json visibility -q .visibility | grep -q PUBLIC || fail "$REPO is not there, or nobody can see it"
    last=$(gh release list -R "$REPO" --exclude-drafts --limit 1 --json tagName -q '.[].tagName' | sed 's/^v//')
    newest=$(printf '%s\n%s\n' "${last:-0.0.0}" "$version" | sort -t. -k1,1n -k2,2n -k3,3n | tail -1)
    [ "$version" != "$last" ] && [ "$newest" = "$version" ] || fail "$last is out already"
fi
LC_ALL=C grep -aqE '/(Users|home)/[A-Za-z]' "$program" && fail "the program names a folder of the computer it was built on"

out=$PWD/vid-out/vid-release/${try:+try-}$version
rm -rf "$out"
sh vid-tools/vid-news.sh new "$version" > "$T/new"
set --
while IFS= read -r line; do set -- "$@" "$line"; done < "$T/new"
sh vid-tools/vid-sign.sh "$program" "$version" "$KEY" "$out" "$@"

# The engine's licence (AGPL) gives everybody who gets vid the right to its source.
# Only the files: the number of a commit would lead into the private history.
git archive --prefix="vid-$version/" -o "$out/vid-source.tar.gz" "$(git rev-parse 'HEAD^{tree}')" \
    vid-crates vid-device vid-fonts vid-patches vid-tools .cargo Cargo.toml Cargo.lock rust-toolchain.toml rustfmt.toml vid-docs/vid-news.md
! gunzip -c "$out/vid-source.tar.gz" 2> /dev/null | git get-tar-commit-id > /dev/null 2>&1 || fail "the source names a commit"
mkdir "$T/source"
tar -xzf "$out/vid-source.tar.gz" -C "$T/source"
{
    # Addresses of people, folders of a home, and addresses in somebody's Tailscale.
    LC_ALL=C grep -rIhoE '[A-Za-z0-9._+-]+@(gmail|outlook|hotmail|yahoo|icloud|proton)\.[a-z]+|/Users/[a-z]+' "$T/source" || :
    LC_ALL=C grep -rIhoE '\b100\.(6[4-9]|[7-9][0-9]|1[01][0-9]|12[0-7])\.[0-9]+\.[0-9]+\b' "$T/source" | grep -vE '^100\.64\.0\.|^100\.127\.' || :
} | sort -u > "$T/personal"
[ ! -s "$T/personal" ] || fail "the source has something personal in it: $(head -3 "$T/personal" | cut -c1-6 | tr '\n' ' ')..."
cp vid-tools/vid-licence.txt "$out/LICENSE.txt"

# As vid does it.
proof() {
    sed '$d' "$1/vid-update.txt" > "$T/said"
    sed -n '$s/^signature //p' "$1/vid-update.txt" | perl -ne 'chomp; print pack("H*", $_)' > "$T/signature"
    openssl dgst -sha256 -verify "$PUBLIC" -signature "$T/signature" "$T/said" > /dev/null || return 1
    gunzip -c "$1/vid-kindle.gz" | cmp -s - "$program"
}
proof "$out" || fail "the signature is wrong"
{
    printf '## What is new\n\n'
    sed 's/^/- /' "$T/new"
    printf '\nOn the Kindle: Settings, Updates, Check now.\n\n'
    printf 'The source is in `vid-source.tar.gz`. The book engine is MuPDF 1.28.7 from https://mupdf.com with the changes in `vid-patches`. Everything together is under the AGPL, see `LICENSE.txt`.\n'
} > "$T/notes"
ls -l "$out" | awk 'NR > 1 { print "      " $5, $9 }'
if [ -n "$try" ]; then
    cat "$T/notes"
    echo "vid $version could go out. Nothing was given out."
    exit 0
fi

gh release create "v$version" -R "$REPO" --title "vid $version" --notes-file "$T/notes" --latest \
    "$out/vid-update.txt" "$out/vid-kindle.gz" "$out/vid-source.tar.gz" "$out/LICENSE.txt"

# What everybody gets now, from outside.
mkdir "$T/back"
for from in latest/download/vid-update.txt "download/v$version/vid-kindle.gz"; do
    tries=0
    until curl -qsfL --cacert vid-crates/vid-kindle/src/vid-roots.txt -o "$T/back/${from##*/}" "$PAGE/$from" &&
        cmp -s "$out/${from##*/}" "$T/back/${from##*/}"; do
        tries=$((tries + 1)); [ $tries -lt 20 ] || fail "$PAGE/$from cannot be fetched, or is something else"
        sleep 3
    done
done
proof "$T/back" || fail "what came back is something else"
echo "vid $version is out: $PAGE"
