#!/bin/sh
# Builds vid's programs for the Kindle into vid-out/, with the pinned compiler.
set -e
# The engine first, in case it has changed. Quick if it has not.
sh "$(dirname "$0")/vid-build-pdf.sh" kindle > /dev/null
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=vid-target/arm
# Without the folders of this computer in it, because others get this program too.
vid-tools/vid-cargo zigbuild --config "target.armv7-unknown-linux-musleabihf.rustflags=['--remap-path-prefix=$HOME/.cargo/registry/src=crates', '--remap-path-prefix=$PWD=vid']" --release --locked --target armv7-unknown-linux-musleabihf -p vid-probe -p vid-read -p vid-kindle
mkdir -p vid-out/vid-check vid-out/vid-read vid-out/vid
cp -f vid-target/arm/armv7-unknown-linux-musleabihf/release/vid-probe vid-out/vid-check/
cp -f vid-device/vid-check.sh vid-out/
cp -f vid-target/arm/armv7-unknown-linux-musleabihf/release/vid-read vid-out/vid-read/
cp -f vid-device/vid-read.sh vid-out/
cp -f vid-target/arm/armv7-unknown-linux-musleabihf/release/vid-kindle vid-out/vid/
cp -f vid-device/vid.sh vid-device/vid-off.sh vid-out/
cp -f vid-device/vid.conf vid-device/vid-install.sh vid-device/vid-first.sh vid-out/vid/
mkdir -p vid-out/vid/vid-boot
cp -f vid-device/vid-boot/*.png vid-out/vid/vid-boot/
