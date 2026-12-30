#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-menu-keys.sh DIRECTORY (menu32.exe and menu64.exe)
set -euo pipefail
out=${1:?expected an output directory}
mkdir -p "$out"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetStdHandle@4 WriteFile@20 GetModuleHandleW@4 >"$tmp/kernel32.def"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS RegisterClassExW@4 CreateWindowExW@48 DefWindowProcW@16 DestroyWindow@4 \
    GetMessageW@16 TranslateMessage@4 DispatchMessageW@4 SetTimer@16 CreateMenu@0 CreatePopupMenu@0 AppendMenuW@16 \
    SetMenu@8 GetMenu@4 >"$tmp/user32.def"
for bits in 32 64; do
    target=i686; machine=x86; cpu=i386
    if [[ $bits == 64 ]]; then
        target=x86_64; machine=x64; cpu=i386:x86-64
        sed -i 's/@[0-9]*$//' "$tmp"/*.def
    fi
    for dll in user32 kernel32; do
        llvm-dlltool -m "$cpu" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -fno-builtin \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_menu_keys.c" -o "$tmp/menu.obj"
    lld-link /machine:$machine /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
        /out:"$out/menu$bits.exe" "$tmp/menu.obj" "$tmp"/*.lib
done
