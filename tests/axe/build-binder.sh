#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=${1:?pass an absolute Bionic scratch directory}
build(){
  dest=$1
  shift
  clang --target=x86_64-linux-android34 -D_GNU_SOURCE -isystem /usr/include/x86_64-linux-gnu \
    -fPIE -pie -nostdlib -ffreestanding -fno-stack-protector -fuse-ld=lld -O2 \
    -Wl,-e,_start,--dynamic-linker=/system/bin/linker64 -L"$out/system/lib64" \
    "$@" binder.c -lc -o "$out/system/bin/$dest"
}
build binder-server -DSERVER
build binder-client
