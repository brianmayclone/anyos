#!/bin/sh
# Host verification of the same no_std encoder that rdpd links.
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
rustc +stable --edition 2021 --crate-name libgpu_abi --crate-type rlib ../libgpu_abi/src/lib.rs -O -o "$tmp/liblibgpu_abi.rlib"
rustc +stable --edition 2021 --crate-name libvideo_encoder --crate-type rlib src/lib.rs -O --extern libgpu_abi="$tmp/liblibgpu_abi.rlib" -o "$tmp/liblibvideo_encoder.rlib"
rustc +stable --edition 2021 --test tests/roundtrip.rs -O -L "$tmp" --extern libvideo_encoder="$tmp/liblibvideo_encoder.rlib" -o "$tmp/roundtrip"
"$tmp/roundtrip" --nocapture --test-threads=1
if [ "${1:-}" = --nvenc ]; then
    # NV_CODEC_INCLUDE points at the directory containing ffnvcodec/.
    cc -std=c11 -O2 -Wall -Wextra -Werror -I"${NV_CODEC_INCLUDE:-/usr/include}" \
        -c ../../drivers/gpu/nvidia/nvenc.c -o "$tmp/nvenc.o"
    ar rcs "$tmp/libnvprovider.a" "$tmp/nvenc.o"
    rustc +stable --edition 2021 tests/nvenc/main.rs -O -L "$tmp" \
        --extern libvideo_encoder="$tmp/liblibvideo_encoder.rlib" \
        -l static=nvprovider -l cuda -l nvidia-encode -o "$tmp/nvenc"
    "$tmp/nvenc"
fi
