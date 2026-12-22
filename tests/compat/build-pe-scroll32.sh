#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=$1
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryA@4 GetProcAddress@8 \
    FreeLibrary@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS RegisterClassExA@4 CreateWindowExA@48 DestroyWindow@4 GetScrollPos@8 SetScrollPos@16 GetScrollInfo@12 SetScrollInfo@16 GetScrollRange@16 SetScrollRange@20 >"$work/user32.def"
for dll in kernel32 user32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_scroll32.c" -o "$work/probe.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out/scroll32.exe" \
    "$work/probe.obj" "$work/kernel32.lib" "$work/user32.lib"
