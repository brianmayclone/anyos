#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-draw-state.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4 GetModuleHandleA:4 GetProcAddress:8 GetLastError:0)
user32=(DrawStateW:40 DrawStateA:40 GetSysColor:4 CreateIconIndirect:4 CreateWindowExA:48)
gdi32=(CreateCompatibleDC:4 CreateDIBSection:24 CreateBitmap:20 CreateSolidBrush:4 SelectObject:8 SetPixelV:16)
ntdll=(LdrLoadDll:16 LdrGetDllHandle:16 LdrUnloadDll:4 LdrGetProcedureAddress:16)
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32 user32 gdi32 ntdll; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$link" = x86 ]; then printf '%s@%s\n' "${item%:*}" "${item#*:}"; else printf '%s\n' "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$triple" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_draw_state.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/user32.lib" "$work/gdi32.lib" "$work/ntdll.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 start "${1:-drawstate64.exe}"
build i686-pc-windows-msvc i386 x86 start "${2:-drawstate32.exe}"
