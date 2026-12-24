#!/bin/sh
# Compile Forger and the libraries it loads for anyOS, without the image.
set -eu
cd "$(dirname "$0")/../.."
export RUSTFLAGS="-Awarnings"
flags="--release --quiet -j${JOBS:-3} --target x86_64-anyos-user.json -Zbuild-std=core,alloc -Zbuild-std-features=compiler-builtins-mem"
# Each part has its own target directory, so that they run side by side.
pids=""
for lib in libgl libphysics
do
    nice -n 10 cargo build $flags --manifest-path "libs/$lib/Cargo.toml" --target-dir "build/check/$lib" &
    pids="$pids $!"
done
nice -n 10 cargo build $flags -p forger --target-dir build/check/forger &
for pid in $pids $!
do
    wait "$pid"
done
echo "Forger, libgl and libphysics compile for anyOS"
