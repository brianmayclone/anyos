#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-typelib-walk.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
libs=()
while read -r dll names; do
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS $names >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
    libs+=("$work/$dll.lib")
done <<'L'
kernel32 ExitProcess GetTickCount GetCommandLineW GetStdHandle WriteFile ReadFile CreateFileW
user32 wvsprintfA
shell32 CommandLineToArgvW
ole32 CoInitialize CLSIDFromString
oleaut32 SysFreeString LoadRegTypeLib LoadTypeLibEx
L
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_typelib_walk.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$1" "$work/test.obj" "${libs[@]}"
