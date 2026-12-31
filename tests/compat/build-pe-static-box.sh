#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-static-box.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 GetModuleHandleA@4 >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY COMCTL32.dll' EXPORTS InitCommonControls@0 >"$tmp/common.def"
printf '%s\n' 'LIBRARY USER32.dll' EXPORTS RegisterClassExW@4 CreateWindowExW@48 DefWindowProcW@16 \
    DestroyWindow@4 IsWindow@4 IsWindowVisible@4 ShowWindow@8 MoveWindow@24 GetWindowRect@8 GetParent@4 \
    BeginDeferWindowPos@4 DeferWindowPos@32 EndDeferWindowPos@4 >"$tmp/user.def"
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for dll in kernel common user; do llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_static_box.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$output" "$tmp/test.obj" "$tmp"/{kernel,common,user}.lib
done
