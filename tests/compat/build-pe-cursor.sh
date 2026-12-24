#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
python3 "$here/windows_cursor.py" "$work/test.cur" "$work/cursor_file.h"
echo '7 CURSOR "test.cur"' >"$work/test.rc"
(cd "$work" && llvm-rc /fo test.res test.rc)
build() {
    local out=$1 target=$2 machine=$3 arch=$4
    imports() {
        local dll=$1
        shift
        if [[ $machine == x64 ]]; then set -- "${@%@*}"; fi
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    }
    imports kernel32 GetModuleHandleA@4 ExitProcess@4 GetTempPathW@8 CreateFileW@28 WriteFile@20 CloseHandle@4 DeleteFileW@4 GetLastError@0
    imports user32 LoadCursorA@8 LoadCursorW@8 LoadImageW@24 LoadCursorFromFileW@4 DestroyCursor@4 GetIconInfo@8
    imports gdi32 CreateCompatibleDC@4 GetDIBits@28 DeleteObject@4
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector \
        -Wall -Wextra -Werror -I"$work" -c "$here/windows_cursor.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out" "$work/test.obj" "$work/test.res" "$work"/{kernel32,user32,gdi32}.lib
}
build "$1" i686 x86 i386
build "$2" x86_64 x64 i386:x86-64
