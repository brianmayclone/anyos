#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
if [[ ${2:-x86} == x64 ]]; then
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS WideCharToMultiByte GetLastError SetLastError lstrlenA lstrlenW ExitProcess >"$work/kernel32.def"
    llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
    target=x86_64
    machine=x64
else
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS WideCharToMultiByte@32 GetLastError@0 SetLastError@4 lstrlenA@4 lstrlenW@4 ExitProcess@4 >"$work/kernel32.def"
    llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    target=i686
    machine=x86
fi
clang --target="$target"-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_strings32.c" -o "$work/strings.obj"
flags=()
if [[ ${2:-x86} == fixed32 ]]; then
    flags=(/fixed /base:0x400000)
fi
lld-link "${flags[@]}" /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/strings.obj" "$work/kernel32.lib"
