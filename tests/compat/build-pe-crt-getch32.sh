#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-crt-getch32.sh OUTPUT.exe
# In Terminal, after GETCH32 ready, type b, Up, F5, c without Enter or echo.
set -euo pipefail
out=${1:?expected a PE32 output path}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetStdHandle@4 WriteFile@20 >"$work/k.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
printf '%s\n' 'LIBRARY api-ms-win-crt-conio-l1-1-0.dll' EXPORTS _getch >"$work/c.def"
llvm-dlltool -m i386 -d "$work/c.def" -l "$work/c.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_crt_getch32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$out" "$work/client.obj" "$work"/*.lib
