#!/bin/sh
# SPDX-License-Identifier: MIT
# Run the resulting PE32 console probe in WXE. Expect exit 0.
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryA@4 GetProcAddress@8 FreeLibrary@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY ddraw.dll' EXPORTS DirectDrawCreate@12 DirectDrawCreateEx@16 DirectDrawEnumerateExA@12 >"$work/ddraw.def"
for dll in kernel32 ddraw; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_ddraw32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work/kernel32.lib" "$work/ddraw.lib"
