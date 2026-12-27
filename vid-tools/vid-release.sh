#!/bin/sh
# Gives out the version at the top of vid-docs/vid-news.md from this Mac, in case the pipeline
# (vid-tools/vid-rollout.sh) cannot. With --try nothing leaves this computer.
set -e
cd "$(dirname "$0")/.."
try=''
[ "$1" = --try ] && try=--try
[ -z "$(git status --porcelain)" ] || { echo "vid-release: commit the changes first" >&2; exit 1; }
sh vid-tools/vid-news.sh check
# VID_TESTED=1 if that was done a moment ago.
[ -n "$VID_TESTED" ] || sh vid-tools/vid-test.sh
sh vid-tools/vid-build.sh > /dev/null 2>&1 || { echo "vid-release: it cannot be built" >&2; exit 1; }
sh vid-tools/vid-publish.sh $try vid-out/vid/vid-kindle
sh vid-tools/vid-readme.sh $try
