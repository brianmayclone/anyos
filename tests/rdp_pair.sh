#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -r "$out"' EXIT
ssl=third_party/bearssl
cc -I"$ssl/inc" -c apps/rdpclient/tls.c -o "$out/client.o"
cc -I"$ssl/inc" -c system/daemons/rdpd/tls.c -o "$out/server.o"
# Build only the portable client protocol and test server, without anyOS GUI dependencies.
# Reuse the app's crypto feature set and the workspace dependency versions.
cp Cargo.lock "$out/"
{
    printf '[workspace]\n[package]\nname="rdp-pair"\nversion="0.1.0"\nedition="2021"\n[lib]\npath="%s/tests/rdp_pair.rs"\n[dependencies]\n' "$PWD"
    sed -n '/^\[dependencies\]/,/^$/ { /version = /p; }' apps/rdpclient/Cargo.toml
} >"$out/Cargo.toml"
export RUSTFLAGS="-C relocation-model=static -L native=$out -L native=$PWD/$ssl/build_x64 -l static=rdptest -l static=bearssl_x64"
ar rcs "$out/librdptest.a" "$out/client.o" "$out/server.o"
cargo +stable test --offline --manifest-path "$out/Cargo.toml" --lib "$@"
