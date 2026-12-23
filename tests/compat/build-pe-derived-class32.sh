#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
def() {
    dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
def kernel32 ExitProcess@4 GetLastError@0 Sleep@4
def user32 GetClassInfoW@12 GetClassInfoA@12 GetClassInfoExW@12 RegisterClassW@4 RegisterClassA@4 \
    GetClassNameW@12 CreateWindowExW@48 CreateWindowExA@48 DestroyWindow@4 DefWindowProcW@16 \
    SendMessageW@16 CallWindowProcW@20 SetWindowLongW@12 GetWindowTextW@12 \
    GetParent@4 PeekMessageW@20 DispatchMessageW@4
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_derived_class32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
