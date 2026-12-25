#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-owned-popups.sh [OUT64]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4 GetLastError:0)
user32=(CreateWindowExW:48 DestroyWindow:4 ShowWindow:8 IsWindowVisible:4 ShowOwnedPopups:8 GetWindow:8 SetWindowLongPtrW:12
    GetWindowLongPtrW:8 RegisterClassW:4 DefWindowProcW:16)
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
        -c "$(dirname "$0")/windows_owned_popups.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/user32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 mainCRTStartup "${1:-ownedpopups64.exe}"
