#!/bin/sh
# Runs on the server when something was pushed there: starts the pipeline for
# main or vid-try/..., and shows what it does. It goes on if nobody watches.
branch='' commit=''
while read -r _ new ref; do
    case $ref in refs/heads/main | refs/heads/vid-try/*) ;; *) continue ;; esac
    case $new in *[!0]*) ;; *) continue ;; esac
    [ "$branch" = main ] || { branch=${ref#refs/heads/} commit=$new; }
done
[ -n "$branch" ] || exit 0
build=vid-pipeline-build.service rollout=vid-pipeline-rollout.service
busy() { case $(systemctl is-active "$1") in activating | active | deactivating) return 0 ;; esac; return 1; }
# Nothing is stopped while it is being given out.
while busy $rollout; do sleep 2; done
echo "$branch $commit" > vid-wanted.new && mv -f vid-wanted.new vid-wanted
since=$(date +%s)
sudo -n systemctl restart --no-block $build || exit 1
journalctl -q -f -o cat --since "@$since" -t vid-build -t vid-rollout &
shown=$!
trap 'kill $shown 2>/dev/null' EXIT
sleep 3
while busy $build || busy $rollout || { sleep 2; busy $rollout; }; do sleep 2; done
sleep 1
for unit in $build $rollout; do
    if systemctl -q is-failed $unit; then echo "FAILED: $unit. Nothing more was done."; exit 0; fi
done
echo "done"
