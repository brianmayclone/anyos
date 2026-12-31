#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-path-cch.sh PE32+.exe [PE32.exe]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src=$(dirname "$0")/windows_path_cch.c
# Name and size of the arguments on the stack of a PE32 program.
library() { # machine dll name:bytes...
    local item
    {
        printf 'LIBRARY %s.dll\nEXPORTS\n' "$2"
        for item in "${@:3}"; do
            if [ "$1" = i386 ]; then printf '%s@%s\n' "${item%:*}" "${item#*:}"; else printf '%s\n' "${item%:*}"; fi
        done
    } >"$work/$2.def"
    llvm-dlltool -m "$1" -k -d "$work/$2.def" -l "$work/$2.lib"
}
build() { # target, machine of the import library, of the linker, output
    library "$2" kernel32 ExitProcess:4 LocalFree:4
    library "$2" api-ms-win-core-path-l1-1-0 PathCchCanonicalizeEx:16 PathAllocCanonicalize:12 PathCchCombine:16 PathCchAppend:12 \
        PathCchAppendEx:16 PathCchAddBackslash:8 PathCchIsRoot:4 PathCchRemoveBackslash:8 PathCchRemoveFileSpec:8
    clang --target="$1" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$src" -o "$work/test.obj"
    lld-link /machine:"$3" /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console /timestamp:0 \
        /out:"$4" "$work/test.obj" "$work"/*.lib
}
build x86_64-pc-windows-msvc i386:x86-64 x64 "$1"
if [ $# -gt 1 ]; then build i686-pc-windows-msvc i386 x86 "$2"; fi
