#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -r "$out"' EXIT
ssl=third_party/bearssl
cc -I"$ssl/inc" -c apps/rdpclient/tls.c -o "$out/client.o"
cc -I"$ssl/inc" -c system/daemons/rdpd/tls.c -o "$out/server.o"
rustc -C relocation-model=static --edition 2021 --test tests/rdp_pair.rs -o "$out/pair" -C link-arg="$out/client.o" -C link-arg="$out/server.o" -C link-arg="$ssl/build_x64/libbearssl_x64.a"
"$out/pair"
