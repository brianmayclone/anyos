#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-setup-tree.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # machine target arch out
    local libs=()
    while read -r dll names; do
        [[ $1 == x64 ]] && names=$(sed 's/@[0-9]*//g' <<<"$names")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $names >"$work/$dll.def"
        llvm-dlltool -m "$3" -k -d "$work/$dll.def" -l "$work/$dll.lib"
        libs+=("$work/$dll.lib")
    done <<'L'
kernel32 ExitProcess@4 GetModuleHandleW@4 Sleep@4
user32 DialogBoxIndirectParamW@20 EndDialog@8 SetTimer@16 PostMessageW@16 CreateDialogIndirectParamW@20 GetDlgItem@8 ShowWindow@8 DestroyWindow@4 SendMessageW@16 PeekMessageW@20 TranslateMessage@4 DispatchMessageW@4 CallWindowProcW@20 GetDC@4 ReleaseDC@8 SetWindowLongW@12 SetWindowLongPtrW@12 FillRect@12
gdi32 GetPixel@12 CreateSolidBrush@4 CreateCompatibleDC@4 CreateCompatibleBitmap@12 SelectObject@8 DeleteDC@4 DeleteObject@4
comctl32 ImageList_Create@20 ImageList_AddMasked@12 ImageList_Destroy@4 InitCommonControls@0
L
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_setup_tree.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$4" \
        "$work/test.obj" "${libs[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
