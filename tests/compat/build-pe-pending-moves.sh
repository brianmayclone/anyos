#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-pending-moves.sh OUT64 OUT32
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel="MoveFileExW@12 MoveFileExA@12 GetLastError@0 CreateFileW@28 WriteFile@20 ReadFile@20 CloseHandle@4
    GetFileAttributesW@4 SetFileAttributesW@8 CreateDirectoryW@8 GetCommandLineW@0 ExitProcess@4"
registry="RegOpenKeyExW@20 RegQueryValueExW@24 RegCloseKey@4"
build() { # target machine dlltool-machine output
    local target=$1 machine=$2 tool=$3 out=$4 dll names libs=()
    for dll in kernel32 advapi32; do
        names=$kernel; [ $dll = advapi32 ] && names=$registry
        [ "$tool" = i386 ] || names=$(sed 's/@[0-9]*//g' <<<"$names")
        printf 'LIBRARY %s.dll\nEXPORTS\n%s\n' $dll "$(tr -s ' \n' '\n' <<<"$names")" >"$work/$dll.def"
        llvm-dlltool -k -m "$tool" -d "$work/$dll.def" -l "$work/$dll-$tool.lib"
        libs+=("$work/$dll-$tool.lib")
    done
    clang --target="$target" -Os -ffreestanding -fshort-wchar -fno-stack-protector -Wall -Wextra -Werror \
        -c "$here/windows_pending_moves.c" -o "$work/$tool.obj"
    lld-link "/machine:$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no /timestamp:0 \
        "/out:$out" "$work/$tool.obj" "${libs[@]}"
}
build x86_64-pc-windows-msvc x64 i386:x86-64 "$1"
build i686-pc-windows-msvc x86 i386 "$2"
