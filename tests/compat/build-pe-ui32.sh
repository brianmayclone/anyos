#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS ExitProcess@4 LoadLibraryA@4 GetProcAddress@8 >"$work/kernel32.def"
printf '%s\n' "LIBRARY user32.dll" EXPORTS CreateWindowExA@48 DestroyWindow@4 >"$work/user32.def"
for dll in kernel32 user32; do llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"; done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_ui32.c" -o "$work/ui.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/ui.obj" "$work/kernel32.lib" "$work/user32.lib"
