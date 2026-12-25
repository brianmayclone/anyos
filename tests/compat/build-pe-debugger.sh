#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-debugger.sh [OUT64]
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fshort-wchar -fno-stack-protector -mno-stack-arg-probe \
    -fno-builtin -Wall -Wextra -Werror -c "$here/windows_debugger.c" -o "$work/test.obj"
runtime=' printf strcmp wcsstr wcscpy wcscat _wcslwr '
printf 'LIBRARY kernel32.dll\nEXPORTS\n' >"$work/kernel32.def"
printf 'LIBRARY msvcrt.dll\nEXPORTS\n' >"$work/msvcrt.def"
llvm-nm -u "$work/test.obj" | sed -n 's/.*__imp_//p' | sort -u | while read -r name; do
    case $runtime in *" $name "*) dll=msvcrt ;; *) dll=kernel32 ;; esac
    printf '%s\n' "$name" >>"$work/$dll.def"
done
for dll in kernel32 msvcrt; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"${1:-debugger64.exe}" \
    "$work/test.obj" "$work/kernel32.lib" "$work/msvcrt.lib"
