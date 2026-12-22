#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS LoadLibraryW@4 GetProcAddress@8 VirtualQuery@12 ExitProcess@4 >"$tmp/kernel32.def"
llvm-dlltool -m i386 -k -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS RegisterClassA@4 CreateWindowExA@48 SetWindowLongA@12 DestroyWindow@4 >"$tmp/user32.def"
llvm-dlltool -m i386 -k -d "$tmp/user32.def" -l "$tmp/user32.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_atl32.c" -o "$tmp/atl.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$1" "$tmp/atl.obj" "$tmp/kernel32.lib" "$tmp/user32.lib"
