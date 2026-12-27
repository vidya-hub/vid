#!/bin/sh
# What vid-pipeline-rollout.service does. A version on main that is not out yet is signed
# and given out. Everything else is only tried.
set -eu
from=/run/vid-source built=/run/vid-built
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
export HOME="$T" GH_CONFIG_DIR="$T/gh" GH_PROMPT_DISABLED=1
# The source belongs to another user there.
git config --global --replace-all safe.directory "$from"
key=$CREDENTIALS_DIRECTORY/vid_update-key.pem token=$CREDENTIALS_DIRECTORY/vid_updates-token
read -r branch commit < "$from/vid-wanted"
[ "$(cat "$built/commit")" = "$commit" ] || { echo "something else was built" >&2; exit 1; }
# Its own copy, not the one in which programs of others ran.
git init -q "$T/vid"
cd "$T/vid"
git fetch -q "$from" "refs/heads/$branch"
git checkout -q --detach "$commit"
mkdir -p vid-out/vid
cp "$built/vid-kindle" vid-out/vid/
version=$(sh vid-tools/vid-news.sh version)

sh vid-tools/vid-publish.sh --try vid-out/vid/vid-kindle
[ "$branch" = main ] || exit 0
# Only "not found" means new. Anything else is no answer.
page=$(sed -n 's|^pub const UPDATES: &str = "https://github.com/\(.*\)/releases";|\1|p' vid-crates/vid-kindle/src/lib.rs)
code=$(curl -sS -o /dev/null -w '%{http_code}' "https://api.github.com/repos/$page/releases/tags/v$version")
case $code in 200 | 404) ;; *) echo "GitHub answered $code" >&2; exit 1 ;; esac
if [ ! -s "$key" ] || [ ! -s "$token" ]; then
    [ "$code" = 200 ] && echo "vid $version is out already" && exit 0
    echo "vid $version is new, but the key or the token is not here yet: vid-tools/vid-rollout.sh key, token" >&2
    exit 1
fi
GH_TOKEN=$(cat "$token"); export GH_TOKEN
if [ "$code" = 200 ]; then
    echo "vid $version is out already"
else
    VID_UPDATE_KEY=$key sh vid-tools/vid-publish.sh vid-out/vid/vid-kindle
fi
sh vid-tools/vid-readme.sh
