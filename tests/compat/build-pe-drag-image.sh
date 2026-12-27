#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-drag-image.sh PE32.exe PE32+.exe
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
declare -A names=(
    [kernel32]='GetModuleHandleW@4 ExitProcess@4'
    [user32]='CreateWindowExW@48 RegisterClassW@4 DefWindowProcW@16 DestroyWindow@4 GetWindowRect@8 ClientToScreen@8 GetDC@4 ReleaseDC@8'
    [gdi32]='GetPixel@12 PatBlt@24 CreateCompatibleDC@4 CreateCompatibleBitmap@12 SelectObject@8 DeleteDC@4 DeleteObject@4'
    [comctl32]='ImageList_Create@20 ImageList_Add@12 ImageList_Destroy@4 ImageList_BeginDrag@16 ImageList_EndDrag@0 ImageList_DragEnter@12 ImageList_DragLeave@4 ImageList_DragMove@8 ImageList_DragShowNolock@4 ImageList_GetDragImage@8'
)
for bits in 32 64; do
    if [[ $bits == 32 ]]; then machine=i386 target=i686 link=x86 out=$1; else machine=i386:x86-64 target=x86_64 link=x64 out=$2; fi
    for dll in "${!names[@]}"; do
        list=${names[$dll]}
        if [[ $bits == 64 ]]; then list=$(sed 's/@[0-9]*//g' <<<"$list"); fi
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list >"$tmp/$dll.def"
        llvm-dlltool -m $machine -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    done
    clang --target=$target-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar -mno-stack-arg-probe \
        -Wall -Wextra -Wno-missing-field-initializers -Wno-missing-braces -Wno-int-conversion -Werror -c "$(dirname "$0")/windows_drag_image.c" -o "$tmp/main.obj"
    lld-link /machine:$link /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:windows /out:"$out" "$tmp/main.obj" "$tmp"/*.lib
done
