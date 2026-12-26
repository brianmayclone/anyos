#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build the probe for the order of windows: build-pe-window-order.sh PE32+.exe PE32.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() { # DLL NAME...
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    llvm-dlltool -k -m i386 -d "$work/$1.def" -l "$work/$1-32.lib"
    sed -i 's/@.*//' "$work/$1.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$1.def" -l "$work/$1-64.lib"
}
library kernel32 ExitProcess@4 Sleep@4
library user32 CreateWindowExA@48 DestroyWindow@4 EnumWindows@8 SetForegroundWindow@4 GetForegroundWindow@0 \
    PeekMessageA@20 DispatchMessageA@4 DefWindowProcA@16 RegisterClassA@4 \
    SetWindowLongA@12 GetWindowLongA@8 SetWindowLongPtrA GetWindowLongPtrA EnableWindow@8 IsWindowEnabled@4
build() { # OUT WIDTH TRIPLE MACHINE [LINKER OPTION]
    clang --target="$3-pc-windows-msvc" -O2 -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_window_order.c" -o "$work/test$2.obj"
    lld-link "/machine:$4" /nodefaultlib /entry:mainCRTStartup /subsystem:console "${@:5}" /out:"$1" \
        "$work/test$2.obj" "$work/kernel32-$2.lib" "$work/user32-$2.lib"
}
build "$1" 64 x86_64 x64
build "$2" 32 i686 x86 /safeseh:no
