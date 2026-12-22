#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 GetLastError@0 SetLastError@4 \
    GetModuleHandleExA@12 GetModuleHandleA@4 GetModuleHandleW@4 LoadLibraryA@4 LoadLibraryW@4 \
    GetModuleFileNameA@12 GetModuleFileNameW@12 GetProcAddress@8 FreeLibrary@4 >"$work/kernel32.def"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_module_name32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work/kernel32.lib"
