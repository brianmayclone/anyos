#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-other-thread.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(GetLastError:0 SetLastError:4 Sleep:4 CreateThread:24 GetStdHandle:4 WriteFile:20 ExitProcess:4)
user32=(RegisterClassExW:4 CreateWindowExW:48 DefWindowProcW:16 GetMessageW:16 DispatchMessageW:4 InvalidateRect:12
    ValidateRect:8 UpdateWindow:4 SendMessageW:16 RedrawWindow:16 GetClientRect:8 GetWindowRect:8 SetWindowTextW:8 SetWindowTextA:8
    GetWindowTextW:12 GetWindowTextA:12 GetWindowTextLengthW:4 ShowWindow:8 SetWindowPos:28 MoveWindow:24 EnableWindow:8
    IsWindowEnabled:4 IsWindowVisible:4 GetDC:4 ReleaseDC:8 ClientToScreen:8 ScreenToClient:8)
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32 user32; do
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
        -c "$(dirname "$0")/windows_other_thread.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/user32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 start "${1:-otherthread64.exe}"
build i686-pc-windows-msvc i386 x86 start "${2:-otherthread32.exe}"
