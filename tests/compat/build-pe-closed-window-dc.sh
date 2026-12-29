#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-closed-window-dc.sh OUT64 OUT32
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4 GetLastError:0 SetLastError:4 CreateThread:24 WaitForSingleObject:8)
gdi32=(CreateCompatibleDC:4 DeleteDC:4 SetLayout:8 BitBlt:36 PatBlt:24
    CreateBitmap:20 SelectObject:8 DeleteObject:4)
user32=(IsWindow:4 CreateWindowExW:48 DestroyWindow:4 GetDC:4 GetWindowDC:4 GetDCEx:12 ReleaseDC:8 GetClientRect:8
    ClientToScreen:8 UpdateLayeredWindow:36
    RegisterClassW:4 DefWindowProcW:16)
build() {
    local triple=$1 machine=$2 link=$3 out=$4 dll item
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
    clang --target="$triple" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin -fshort-wchar \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_closed_window_dc.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:start /subsystem:console /timestamp:0 /out:"$out" \
        "$work"/{test.obj,kernel32.lib,gdi32.lib,user32.lib}
}
build x86_64-pc-windows-msvc i386:x86-64 x64 "$1"
build i686-pc-windows-msvc i386 x86 "$2"
