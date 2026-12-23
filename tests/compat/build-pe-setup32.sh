#!/bin/sh
# SPDX-License-Identifier: MIT
# Build setup32.exe in the directory OUT.
set -eu
src=$(dirname "$0")
out=$1
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS LoadLibraryA@4 GetProcAddress@8 WinExec@8 CreateProcessA@40 \
    WaitForSingleObject@8 GetExitCodeProcess@8 CloseHandle@4 GetLastError@0 ExitProcess@4 >"$work/k.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$src/windows_setup32.c" -o "$work/setup.obj"
printf '%s\n' 'LANGUAGE 7, 1' '7 RCDATA { "one" }' 'Named RCDATA { "two" }' >"$work/setup.rc"
llvm-rc /fo "$work/setup.res" "$work/setup.rc"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out/setup32.exe" \
    "$work/setup.obj" "$work/setup.res" "$work/k.lib"
