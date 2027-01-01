#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-no-smart-card.sh OUT32 OUT64 (absolute paths)
set -euo pipefail
dlls='kernel32 winscard'
kernel32=(ExitProcess:4 GetModuleHandleW:4 GetProcAddress:8)
winscard=(SCardEstablishContext:16 SCardReleaseContext:4 SCardListReadersW:16)
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # target, machine, output
    local dll item
    for dll in $dlls; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$2" = i386 ]; then echo "${item%:*}@${item#*:}"; else echo "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -k -m "$2" -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$1-pc-windows-msvc" -Os -ffreestanding -fshort-wchar -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c windows_no_smart_card.c -o "$work/t.obj"
    lld-link /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console "/out:$3" "$work/t.obj" "$work"/*.lib
}
build i686 i386 "$1"
build x86_64 i386:x86-64 "$2"
