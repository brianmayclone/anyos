#!/bin/bash
# Run in the disposable LXE rootfs. Use the same CMake targets as the host.
set -eu
cd /opt/selfhost
export PATH="$PWD/rust/bin:/usr/bin:/bin:/usr/sbin:/sbin"
export CARGO_HOME="$PWD/cargo"
export CARGO_NET_OFFLINE=true
export CARGO_BUILD_JOBS=${JOBS:-2}
export HOME=/root
export TMPDIR=/tmp
target=${1:-kernel}
case "$target" in
  kernel|image|bios-image|check) ;;
  *) echo "usage: $0 [kernel|image|bios-image|check]" >&2; exit 2 ;;
esac
# Staging an exFAT tree does not preserve POSIX executable bits.
chmod +x rust/bin/cargo rust/bin/rustc rust/bin/rustdoc rust/lib/rustlib/x86_64-unknown-linux-gnu/bin/*
test "$(command -v rustc)" = "$PWD/rust/bin/rustc"
test "$(command -v cargo)" = "$PWD/rust/bin/cargo"
rustc -Vv
cargo -V
if ! test -f .sources-ready; then
    tar -xf source.tar
    touch .sources-ready
fi
cd anyos
cargo metadata --offline --format-version 1 --no-deps > ../workspace.json
test -s ../workspace.json
echo SELFHOST_WORKSPACE_OK
if [ "$target" = check ]; then exit 0; fi
case "$target" in
    image|bios-image)
        make --version
        awk 'BEGIN { exit (6 * 7 != 42) }'
        ;;
esac
nasm -v
cmake --version
ninja --version
cmake -S . -B ../build -G Ninja -DRUSTUP_EXECUTABLE=OFF
cmake --build ../build --target "$target" --parallel "$CARGO_BUILD_JOBS"
test -s ../build/kernel/x86_64-anyos/release/anyos_kernel.elf
case "$target" in
    image) test -s ../build/anyos-uefi.img ;;
    bios-image) test -s ../build/anyos.img ;;
esac
echo "SELFHOST_BUILD_OK $target"
