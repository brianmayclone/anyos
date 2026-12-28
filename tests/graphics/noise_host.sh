#!/bin/sh
# Tests of libs/libnoise and of the gate of Forger's servers on the host. The workspace of anyOS builds for
# anyOS only, so the libraries are reached from a folder outside of it.
set -e
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/libs"
cp -r "$root/libs/libnoise" "$work/libs/libnoise"
for lib in "$root"/libs/*; do
    [ "${lib##*/}" = libnoise ] || ln -s "$lib" "$work/libs/"
done
ln -s "$root/apps" "$work/libs/apps"
ln -s "$root/libs" "$work/libs/libs"
cp "$root/tests/graphics/forger_gate.rs" "$work/libs/libnoise/tests/"
cd "$work/libs/libnoise"
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/build/check/noise}" cargo +stable test -j8 --features host --target x86_64-unknown-linux-gnu "$@"
