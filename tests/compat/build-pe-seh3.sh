#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Run seh3.exe in a PE32 WXE guest. Exit 0 requires true cross-frame unwind.
set -euo pipefail
mkdir -p "${1:?output directory}"
out=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 RaiseException@16 >kernel32.def
printf '%s\n' 'LIBRARY msvcrt.dll' EXPORTS _except_handler3 >msvcrt.def
for lib in kernel32 msvcrt; do
    llvm-dlltool -m i386 -k -d "$lib.def" -l "$lib.lib"
done
clang --target=i686-pc-windows-msvc -Os -fexceptions -fno-stack-protector \
    -Wall -Wextra -Werror -c "$src/windows_seh3.c" -o main.obj
lld-link /machine:x86 /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console \
    /out:"$out/seh3.exe" main.obj kernel32.lib msvcrt.lib
llvm-readobj --coff-imports "$out/seh3.exe" | grep 'Symbol: _except_handler3 '
