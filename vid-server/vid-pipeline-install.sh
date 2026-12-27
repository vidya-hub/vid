#!/bin/sh
# Puts the pipeline on the server, or a newer one in its place. Run there with
# sudo by "vid-tools/vid-rollout.sh setup", with everything it needs beside it. All of it:
#   /opt/vid-pipeline       these scripts, Zig, rustup, the engine's source, the test books
#   /srv/vid-pipeline       where the source is pushed to
#   /etc/vid-pipeline       the key and the token, for nobody but root
#   /var/lib/vid-pipeline   what the tests and the build need, made by them
#   vid-pipeline-build.service and vid-pipeline-rollout.service
# To take it away: remove these. Nothing else on the machine is changed.
set -eu
cd "$(dirname "$0")"
owner=$SUDO_USER
at=/opt/vid-pipeline
install -d -m 755 $at $at/bin $at/given $at/given/books
install -d -m 700 /etc/vid-pipeline
install -m 755 vid-pipeline-build.sh vid-pipeline-rollout.sh $at/
[ ! -d given ] || { install -m 644 given/*.tar.gz $at/given/; install -m 644 given/books/* $at/given/books/; }
# The one that is here already. Its compilers stay as they are; the pipeline has its own.
install -m 755 "$(getent passwd "$owner" | cut -d: -f6)/.cargo/bin/rustup" $at/bin/rustup

zig=zig-aarch64-linux-0.17.1
if [ "$(cat $at/zig/vid-which 2> /dev/null)" != $zig ]; then
    curl -fsSL --retry 5 -o zig.tar.xz "https://ziglang.org/download/0.17.1/$zig.tar.xz"
    echo "a1546d5646eb184437918d6635ca6b762a0e889eac09cef720ee7a1ed3fe7795  zig.tar.xz" | sha256sum -c - > /dev/null
    rm -rf $at/zig.new && mkdir $at/zig.new
    tar -xJf zig.tar.xz -C $at/zig.new --strip-components=1 --no-same-owner
    echo $zig > $at/zig.new/vid-which
    rm -rf $at/zig && mv $at/zig.new $at/zig
fi

install -d -m 750 -o "$owner" -g "$owner" /srv/vid-pipeline
[ -d /srv/vid-pipeline/vid.git ] || sudo -u "$owner" git init -q --bare -b main /srv/vid-pipeline/vid.git
install -m 755 -o "$owner" -g "$owner" vid-pipeline-hook.sh /srv/vid-pipeline/vid.git/hooks/post-receive
install -m 644 vid-pipeline-build.service vid-pipeline-rollout.service /etc/systemd/system/
systemctl daemon-reload
echo "the pipeline is there"
