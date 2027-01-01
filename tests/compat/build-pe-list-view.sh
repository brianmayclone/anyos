#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-list-view.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4 Sleep:4)
user32=(GetDpiForWindow:4 SetProcessDPIAware:0 RegisterClassW:4 GetClassNameW:12 GetClassInfoW:12 CreateWindowExW:48 DefWindowProcW:16 DestroyWindow:4 SendMessageW:16
    SendMessageA:16 PeekMessageW:20 TranslateMessage:4 DispatchMessageW:4)
comctl32=(InitCommonControlsEx:4)
gdi32=(CreateFontW:56 DeleteObject:4)
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32 user32 comctl32 gdi32; do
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
        -c "$(dirname "$0")/windows_list_view.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/user32.lib" "$work/comctl32.lib" "$work/gdi32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 start "${1:-listview64.exe}"
build i686-pc-windows-msvc i386 x86 start "${2:-listview32.exe}"
