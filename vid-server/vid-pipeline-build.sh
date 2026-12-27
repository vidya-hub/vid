#!/bin/sh
# What vid-pipeline-build.service does: every test, then the program for the Kindle, for
# the commit named in vid-wanted. What was made is in "out", and only if all went well.
set -eu
cd -P "$STATE_DIRECTORY"
from=/run/vid-source given=/opt/vid-pipeline/given
export HOME="$PWD/home" JOBS=4
export RUSTUP_HOME="$HOME/.rustup" CARGO_HOME="$HOME/.cargo"
export PATH="/opt/vid-pipeline/bin:/opt/vid-pipeline/zig:$CARGO_HOME/bin:/usr/local/bin:/usr/bin:/bin"
mkdir -p "$HOME" out
# The source belongs to another user there.
git config --global --replace-all safe.directory "$from"
read -r branch commit < "$from/vid-wanted"
# After a trial the very same is given out.
if [ "$(cat out/commit 2> /dev/null)" = "$commit" ]; then echo "tested and built before"; exit 0; fi
rm -f out/*

[ -d vid ] || git init -q vid
cd vid
git fetch -q "$from" "+refs/heads/$branch:refs/vid/wanted"
git checkout -q --force --detach "$commit"
git clean -fdq
echo "vid $(sh vid-tools/vid-news.sh version), $(git log -1 --format=%s)"
sh vid-tools/vid-news.sh check

[ -x "$CARGO_HOME/bin/cargo-zigbuild" ] || echo "the first time: fetching the compiler"
rustup -q set profile minimal
rustup -q toolchain install --no-self-update > ../rustup.txt 2>&1 || { tail -n 20 ../rustup.txt; exit 1; }
[ -x "$CARGO_HOME/bin/cargo-zigbuild" ] || vid-tools/vid-cargo install -q cargo-zigbuild --version 0.25.1 --locked
mkdir -p vid-downloads vid-testbooks
for file in "$given"/*-source.tar.gz; do [ -e "vid-downloads/${file##*/}" ] || cp "$file" vid-downloads/; done
for file in "$given"/books/*; do [ -e "vid-testbooks/${file##*/}" ] || cp "$file" vid-testbooks/; done
sh vid-tools/vid-fetch.sh engine
sh vid-tools/vid-fetch.sh books

sh vid-tools/vid-test.sh
echo "building it for the Kindle"
sh vid-tools/vid-build.sh > ../build.txt 2>&1 || { tail -n 40 ../build.txt; exit 1; }
cp vid-out/vid/vid-kindle ../out/
# The last thing, because it says that all went well.
echo "$commit" > ../out/commit
echo "tested and built"
