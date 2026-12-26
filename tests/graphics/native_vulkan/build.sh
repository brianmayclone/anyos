#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build.sh VULKAN_PROBE_DIR OUTPUT: the Vulkan test as a native program. The
# directory is that of tests/graphics/vulkan_probe/build.sh, for its shaders and
# headers. The program takes the place of the console in the small test image:
#   python3 tests/drivers/module_boot.py --no-module --memory 4096 --expect 'PROBE PASS' --log LOG \
#       --file OUTPUT=System/bin/textmode_console \
#       --file build/sysroot/Libraries/libvulkan.so=Libraries/libvulkan.so \
#       --file build/sysroot/System/bin/graphics-service=System/bin/graphics-service
# With --vulkan VULKAN_PROBE_DIR/host it uses the virtual card instead.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
libc=$here/../../../libs/libc64
probe=$(realpath "$1") out=$(realpath -m "$2")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
flags=(--target=x86_64-unknown-none-elf -O2 -ffreestanding -fno-stack-protector -nostdinc -isystem "$libc/include" -I "$probe/mesa/include" -I "$probe/shaders" -w)
clang "${flags[@]}" -c "$here/native.c" -o "$work/native.o"
clang "${flags[@]}" -Dmain=probe -c "$here/../vulkan_probe/probe.c" -o "$work/probe.o"
ld.lld -static -T "$libc/link.ld" "$libc"/obj/{crt0,crti}.o "$work"/{native,probe}.o "$libc/libc64.a" "$libc/obj/crtn.o" -o "$out"
