#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-small-memory.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names="ExitProcess@4 VirtualAlloc@16 VirtualFree@12 VirtualProtect@16 GetWriteWatch@24 ReadProcessMemory@20 WriteProcessMemory@20 CreateThread@24 WaitForSingleObject@8 CloseHandle@4 QueryPerformanceCounter@4 QueryPerformanceFrequency@4 GetCommandLineA@0 GetStdHandle@4 WriteFile@20"
build() { # link target machine out
    local list=$names
    [[ $1 == x64 ]] && list=$(sed 's/@[0-9]*//g' <<<"$names")
    printf '%s\n' "LIBRARY kernel32.dll" EXPORTS $list >"$work/k.def"
    llvm-dlltool -m "$3" -k -d "$work/k.def" -l "$work/k.lib"
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_small_memory.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$4" "$work/test.obj" "$work/k.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
