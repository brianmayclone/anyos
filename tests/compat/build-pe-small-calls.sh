#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-small-calls.sh PE32.exe PE32+.exe
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
declare -A names=(
    [kernel32]='GetModuleHandleW@4 ExitProcess@4 GetLastError@0 Sleep@4 GlobalAlloc@8 GlobalLock@4 GlobalUnlock@4 EnumSystemLocalesA@8 IsValidLanguageGroup@8 GetCurrencyFormatW@24 GetLongPathNameA@12'
    [user32]='CreateWindowExW@48 RegisterClassW@4 DefWindowProcW@16 DestroyWindow@4 PeekMessageW@20 DispatchMessageW@4 SetClipboardViewer@4 GetClipboardViewer@0 ChangeClipboardChain@8 OpenClipboard@4 EmptyClipboard@0 CloseClipboard@0 SetClipboardData@8 CreateCursor@28 CreateIconIndirect@4 GetIconInfo@8 DestroyCursor@4 SetCursor@4'
    [gdi32]='CreateBitmap@20 DeleteObject@4 CreateCompatibleDC@4 DeleteDC@4 EnumFontFamiliesW@16 EnumFontFamiliesA@16 EnumFontFamiliesExA@20'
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
        -Wall -Wextra -Wno-missing-field-initializers -Wno-missing-braces -Wno-int-conversion -Werror -c "$(dirname "$0")/windows_small_calls.c" -o "$tmp/main.obj"
    lld-link /machine:$link /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:windows /out:"$out" "$tmp/main.obj" "$tmp"/*.lib
done
