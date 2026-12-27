#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-fixed-text.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4 GetCommandLineA:0)
gdi32=(CreateCompatibleDC:4 CreateDIBSection:24 SelectObject:8 GetStockObject:4 CreateSolidBrush:4 GdiFlush:0 CreateFontA:56
    GetTextMetricsA:8 GetTextExtentPoint32A:16 ExcludeClipRect:20 SelectClipRgn:8 SaveDC:4 RestoreDC:8 Rectangle:20 PatBlt:24)
user32=(FillRect:12 CreateWindowExA:48 SendMessageA:16 SendMessageW:16)
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32 gdi32 user32; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$link" = x86 ]; then printf '%s@%s\n' "${item%:*}" "${item#*:}"; else printf '%s\n' "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$triple" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin -fshort-wchar -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_fixed_text.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/gdi32.lib" "$work/user32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 mainCRTStartup "${1:-fixedtext64.exe}"
build i686-pc-windows-msvc i386 x86 mainCRTStartup "${2:-fixedtext32.exe}"
