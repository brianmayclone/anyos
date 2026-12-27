#!/bin/sh
# Tests of libs/libnoise on the host. The workspace of anyOS builds for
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
cd "$work/libs/libnoise"
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/build/check/noise}" cargo +stable test -j8 --features host --target x86_64-unknown-linux-gnu "$@"
