#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-memory-speed.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4 GetStdHandle:4 WriteFile:20 QueryPerformanceCounter:4 QueryPerformanceFrequency:4 RtlFillMemory:12)
msvcrt=(memcpy memmove memset memcmp memchr strlen)
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32 msvcrt; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$link" = x86 ] && [ "$dll" = kernel32 ]; then printf '%s@%s\n' "${item%:*}" "${item#*:}"; else printf '%s\n' "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$triple" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_memory_speed.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/msvcrt.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 start "${1:-memspeed64.exe}"
build i686-pc-windows-msvc i386 x86 start "${2:-memspeed32.exe}"
