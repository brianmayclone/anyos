#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY user32.dll' EXPORTS CreateMenu@0 CreatePopupMenu@0 AppendMenuA@16 InsertMenuA@20 ModifyMenuA@20 AppendMenuW@16 ModifyMenuW@20 GetMenuStringW@20 GetMenuState@12 CheckMenuItem@12 GetSubMenu@8 RemoveMenu@12 IsMenu@4 DestroyMenu@4 InsertMenuW@20 GetMenuItemCount@4 GetMenuItemID@8 GetMenuItemInfoW@16 SetMenuItemInfoW@16 EnableMenuItem@12 DeleteMenu@12 SetMenuItemBitmaps@20 >"$tmp/user32.def"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetACP@0 >"$tmp/kernel32.def"
for arch in 32 64; do
    target=i686; machine=x86; cpu=i386
    if [[ $arch == 64 ]]; then
        target=x86_64; machine=x64; cpu=i386:x86-64
        sed -i 's/@[0-9]*$//' "$tmp"/*.def
    fi
    for dll in user32 kernel32; do
        llvm-dlltool -m "$cpu" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_menu.c" -o "$tmp/menu.obj"
    lld-link /machine:$machine /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$1$arch.exe" "$tmp/menu.obj" "$tmp"/*.lib
done
