#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-destroy-geometry.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 GetModuleHandleW@4 GetLastError@0 GetStdHandle@4 \
    GetCurrentProcess@0 DuplicateHandle@28 CloseHandle@4 GetFileType@4 HeapCreate@12 HeapAlloc@12 \
    HeapDestroy@4 >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY USER32.dll' EXPORTS RegisterClassExW@4 CreateWindowExW@48 DestroyWindow@4 IsWindow@4 \
    DefWindowProcW@16 GetWindowRect@8 GetClientRect@8 ClientToScreen@8 ScreenToClient@8 >"$tmp/user.def"
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for dll in kernel user; do llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_destroy_geometry.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$output" "$tmp/test.obj" "$tmp/kernel.lib" "$tmp/user.lib"
done
