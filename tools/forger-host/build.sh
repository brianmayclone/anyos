#!/bin/sh
# Build libgl for Linux and the harness, then run it with the arguments.
set -eu
cd "$(dirname "$0")"
root=$(cd ../.. && pwd)
export CARGO_TARGET_DIR="$PWD/target"
export RUSTFLAGS="${RUSTFLAGS:-} -Awarnings"
jobs=${JOBS:-8}
nice -n 10 cargo +stable rustc -q -j"$jobs" --release \
    --manifest-path "$root/libs/libgl/Cargo.toml" --features host \
    --crate-type cdylib -- -C link-arg=-lc \
    -C link-arg=-Wl,--defsym=rust_eh_personality=0,--defsym=_Unwind_Resume=0
nice -n 10 cargo +stable build -q -j"$jobs" --release
release="$CARGO_TARGET_DIR/x86_64-unknown-linux-gnu/release"
export ANYOS_HOST_LIBRARIES="$release/Libraries"
mkdir -p "$ANYOS_HOST_LIBRARIES"
cp "$release/liblibgl.so" "$ANYOS_HOST_LIBRARIES/libgl.so"
[ $# -eq 0 ] || exec "$release/forger-host" "$@"
