#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-desktop-owner.sh PE32.exe PE32+.exe
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
lib() { local name=$1; shift; printf '%s\n' "LIBRARY $name" EXPORTS "$@" >"$tmp/$name.def"; }
lib KERNEL32.dll ExitProcess@4 GetTickCount@0
lib USER32.dll MsgWaitForMultipleObjects@20 RegisterClassW@4 CreateWindowExW@48 DefWindowProcW@16 PeekMessageW@20 \
    DispatchMessageW@4 ShowWindow@8 DestroyWindow@4 GetDesktopWindow@0 GetForegroundWindow@0 GetWindow@8 SetWindowLongW@12
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//; s/^SetWindowLongW$/SetWindowLongPtrW/' "$tmp"/*.def
    fi
    for name in KERNEL32 USER32; do llvm-dlltool -m "$arch" -k -d "$tmp/$name.dll.def" -l "$tmp/$name.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_desktop_owner.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$output" "$tmp/test.obj" "$tmp"/{KERNEL32,USER32}.lib
done
