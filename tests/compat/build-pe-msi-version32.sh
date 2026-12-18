#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS LoadLibraryA@4 GetProcAddress@8 GetModuleFileNameW@12 ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY msi.dll' EXPORTS 'MsiGetFileVersionW@20 @195 NONAME' >"$work/msi.def"
for dll in kernel32 msi; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
llvm-rc /fo "$work/version.res" "$(dirname "$0")/windows_version.rc"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_msi_version32.c" -o "$work/msi.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/msi.obj" "$work/kernel32.lib" "$work/msi.lib" "$work/version.res"
