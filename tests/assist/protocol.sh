#!/bin/sh
# Tests of libs/libassist on the host. The workspace of anyOS builds for
# another target, so they run in a copy outside of it.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
work=${1:-$root/build/assist-test}
mkdir -p "$work/libs" "$work/drivers"
ln -sfn "$root/drivers/module" "$work/drivers/module"
for lib in "$root"/libs/*; do
    [ "${lib##*/}" = libassist ] || ln -sfn "$lib" "$work/libs/${lib##*/}"
done
mkdir -p "$work/libs/libassist"
cp -r "$root/libs/libassist/." "$work/libs/libassist/"
printf '[workspace]\nmembers = ["libs/libassist"]\nresolver = "2"\n' > "$work/Cargo.toml"
cd "$work/libs/libassist"
ASSIST_RELAY="$root/tests/assist/relay.py" exec cargo +stable test --target x86_64-unknown-linux-gnu --features host
