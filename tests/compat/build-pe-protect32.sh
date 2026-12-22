#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS IsBadCodePtr@4 VirtualAlloc@16 VirtualFree@12 IsBadReadPtr@8 IsBadWritePtr@8 VirtualProtect@16 VirtualQuery@12 GetCurrentProcess@0 FlushInstructionCache@12 GetLastError@0 ExitProcess@4 >"$work/kernel32.def"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_protect32.c" -o "$work/protect.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/protect.obj" "$work/kernel32.lib"
