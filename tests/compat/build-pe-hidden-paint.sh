#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-hidden-paint.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # target, machine, entry, output
    local target=$1 machine=$2 entry=$3 out=$4
    clang --target="$target" -Os -ffreestanding -fno-builtin -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_hidden_paint.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:"$entry" /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work/$machine-user32.lib" "$work/$machine-kernel32.lib"
}
imports() { # DLL, name@bytes of the parameters
    local dll=$1; shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/x86.def"
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${@%@*}" >"$work/x64.def"
    llvm-dlltool -k -m i386 -d "$work/x86.def" -l "$work/x86-$dll.lib"
    llvm-dlltool -m i386:x86-64 -d "$work/x64.def" -l "$work/x64-$dll.lib"
}
imports user32 RegisterClassExW@4 CreateWindowExW@48 DefWindowProcW@16 ShowWindow@8 UpdateWindow@4 \
    RedrawWindow@16 InvalidateRect@12 ValidateRect@8 PeekMessageW@20 DispatchMessageW@4 DestroyWindow@4
imports kernel32 ExitProcess@4 GetModuleHandleA@4 Sleep@4
build i686-pc-windows-msvc x86 mainCRTStartup "$1"
build x86_64-pc-windows-msvc x64 mainCRTStartup "$2"
