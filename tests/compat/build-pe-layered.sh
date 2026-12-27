#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-layered.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4 GetLastError:0 GetModuleHandleW:4 Sleep:4 CreateThread:24 WaitForSingleObject:8 GetExitCodeThread:8)
user32=(RegisterClassExW:4 DefWindowProcW:16 CreateWindowExW:48 ShowWindow:8 DestroyWindow:4 GetWindowRect:8
    GetClientRect:8 FillRect:12 GetDC:4 ReleaseDC:8 UpdateLayeredWindow:36 UpdateLayeredWindowIndirect:8
    SetLayeredWindowAttributes:16 GetLayeredWindowAttributes:16 SetWindowLongW:12)
gdi32=(CreateCompatibleDC:4 CreateDIBSection:24 SelectObject:8 CreateSolidBrush:4 DeleteObject:4 DeleteDC:4)
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32 user32 gdi32; do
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
        -c "$(dirname "$0")/windows_layered.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/user32.lib" "$work/gdi32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 start "${1:-layered64.exe}"
build i686-pc-windows-msvc i386 x86 start "${2:-layered32.exe}"
