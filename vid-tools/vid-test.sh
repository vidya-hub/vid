#!/bin/sh
# Every check there is, in about two minutes. Says "all is well" only if it is.
cd "$(dirname "$0")/.." || exit 1
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
W=$PWD/vid-target/vidpdf/kindle
[ "$(uname)" = Darwin ] && here=mac || here=linux
# Runs what it is given and keeps what it says, which is shown if it fails.
check() {
    name=$1; shift
    if "$@" > "$T/$name" 2>&1; then echo "ok    $name"
    else echo "FAIL  $name"; grep -E '^error|FAIL|panicked' -A60 "$T/$name" | grep -vE 'rerun-if|^ +[A-Za-z0-9_-]+ = None' | head -60; : > "$T/failed"; fi
}
# As fast as for the Kindle, but without what only makes it smaller and takes long.
test_in() {
    CARGO_PROFILE_RELEASE_STRIP=false CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 \
        CARGO_TARGET_DIR=vid-target/host vid-tools/vid-cargo "$@"
}
tests() { test_in test --release --no-fail-fast "$@"; }
# The files with tests of vid that are not named here, so that a new one is not forgotten.
others() {
    for file in vid-crates/vid/tests/*.rs; do
        name=${file##*/}; name=${name%.rs}
        case " $* " in *" $name "*) ;; *) printf -- '--test %s ' "$name";; esac
    done
}
for_kindle() {
    CRATE_CC_NO_DEFAULTS=1 CARGO_TARGET_DIR=vid-target/arm-lint \
        CC_armv7_unknown_linux_musleabihf=$W/cc AR_armv7_unknown_linux_musleabihf=$W/ar \
        vid-tools/vid-cargo clippy --workspace --target armv7-unknown-linux-musleabihf -- -D warnings
}
sh vid-tools/vid-build-pdf.sh $here > "$T/$here" 2>&1 && sh vid-tools/vid-build-pdf.sh kindle > "$T/kindle" 2>&1 ||
    { echo "FAIL  the engine"; tail -n 20 "$T"/*; exit 1; }
check format vid-tools/vid-cargo fmt --all --check
check lint vid-tools/vid-cargo clippy --workspace --all-targets -- -D warnings &
check lint-kindle for_kindle &
check compile test_in build --release --workspace --tests &
wait
[ -e "$T/failed" ] && exit 1
# Most of them wait for something most of the time, so they do it side by side. Not on a
# small machine: many of them watch how quick vid is.
turns() { [ "$(getconf _NPROCESSORS_ONLN)" -ge 8 ] || wait; }
check app tests -p vid --lib --bins $(others everywhere opening home) & turns
check app-everywhere tests -p vid --test everywhere & turns
check app-home tests -p vid --test opening --test home & turns
check kindle tests -p vid-kindle --lib --bins --test kindle & turns
check kindle-scans tests -p vid-kindle --test scans & turns
check parts tests --workspace --exclude vid --exclude vid-kindle &
wait
check words test_in test --release --workspace --doc
# These watch the time, so nothing runs beside them.
check start sh vid-tools/vid-test-start.sh &
check boot sh vid-tools/vid-test-boot.sh &
wait
cat "$T"/app* "$T"/kindle* "$T/parts" "$T/words" 2>/dev/null | awk '/^test result/ { p += $4; f += $6 } END { print "      " p " tests passed, " f " failed" }'
[ ! -e "$T/failed" ] && echo "all is well"
