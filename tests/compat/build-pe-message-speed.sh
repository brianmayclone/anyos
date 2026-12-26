#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-message-speed.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(QueryPerformanceCounter:4 QueryPerformanceFrequency:4 GetTickCount:0 Sleep:4
    CreateThread:24 CreateEventW:16 SetEvent:4 WaitForSingleObject:8 CreateProcessW:40 GetExitCodeProcess:8 GetModuleFileNameW:12
    GetCommandLineW:0 GetStdHandle:4 WriteFile:20 ExitProcess:4)
user32=(RegisterClassExW:4 CreateWindowExW:48 DestroyWindow:4 ShowWindow:8 UpdateWindow:4 InvalidateRect:12
    ValidateRect:8 DefWindowProcW:16 SendMessageW:16 PostMessageW:16 PeekMessageW:20
    GetMessageW:16 DispatchMessageW:4 SetTimer:16 KillTimer:8 SetWindowTextW:8 GetClientRect:8
    GetDC:4 ReleaseDC:8 UpdateLayeredWindow:36)
gdi32=(CreateCompatibleDC:4 CreateDIBSection:24 SelectObject:8 BitBlt:36 TextOutW:20 GdiFlush:0)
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
        -c "$(dirname "$0")/windows_message_speed.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/user32.lib" "$work/gdi32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 start "${1:-msgspeed64.exe}"
build i686-pc-windows-msvc i386 x86 start "${2:-msgspeed32.exe}"
