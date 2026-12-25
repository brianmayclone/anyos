#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-fixed-base.sh PE32.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS GetModuleHandleA@4 ExitProcess@4 >"$work/kernel32.def"
llvm-dlltool -k -m i386 -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-builtin -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_fixed_base.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /safeseh:no \
    /dynamicbase:no /fixed:no /out:"$1" "$work/test.obj" "$work/kernel32.lib"
