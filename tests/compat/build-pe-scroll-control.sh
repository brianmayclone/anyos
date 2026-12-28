#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-scroll-control.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 GetModuleHandleW@4 >"$tmp/kernel32.def"
printf '%s\n' 'LIBRARY USER32.dll' EXPORTS RegisterClassExW@4 GetClassInfoExW@12 CreateWindowExW@48 CreateWindowExA@48 DefWindowProcW@16 CallWindowProcW@20 SendMessageW@16 DestroyWindow@4 IsWindow@4 GetClassNameW@12 SetScrollInfo@16 GetScrollInfo@12 GetScrollPos@8 GetCapture@0 GetSystemMetrics@4 >"$tmp/user32.def"
for target in i686 x86_64; do
    arch=i386 output=$1 flags=(/safeseh:no)
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2 flags=()
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for def in "$tmp"/*.def; do llvm-dlltool -m "$arch" -k -d "$def" -l "${def%.def}.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_scroll_control.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:start /subsystem:console "${flags[@]}" /out:"$output" "$tmp/test.obj" "$tmp"/*.lib
done
