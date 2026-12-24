#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-desktop-window.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4 GetStdHandle:4 WriteFile:20)
user32=(GetDesktopWindow:0 CreateWindowExW:48 DestroyWindow:4 IsWindow:4 IsWindowVisible:4 IsWindowEnabled:4 IsIconic:4 IsZoomed:4 IsChild:8 GetWindowRect:8 GetClientRect:8
    GetSystemMetrics:4 GetWindowLongW:8 GetAncestor:8 GetParent:4 GetWindow:8 GetTopWindow:4 GetClassNameW:12 GetWindowThreadProcessId:8 MapWindowPoints:16 MonitorFromWindow:8 GetDpiForWindow:4)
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
        -c "$(dirname "$0")/windows_desktop_window.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/user32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 mainCRTStartup "${1:-desktopwindow64.exe}"
build i686-pc-windows-msvc i386 x86 mainCRTStartup "${2:-desktopwindow32.exe}"
