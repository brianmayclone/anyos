#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-large-image.sh PE32.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS GetModuleHandleA@4 VirtualAlloc@16 ExitProcess@4 >"$work/kernel32.def"
llvm-dlltool -k -m i386 -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_large_image.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /safeseh:no \
    /dynamicbase /out:"$1" "$work/test.obj" "$work/kernel32.lib"
