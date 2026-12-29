#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetTickCount@0 CreateFileW@28 WriteFile@20 CloseHandle@4 ExitProcess@4 >"$work/kernel32.def"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
output=$1
shift
subsystem=console
if [ "${1:-}" = --dialog ]; then
    printf '%s\n' 'LIBRARY user32.dll' EXPORTS MessageBoxW@16 >"$work/user32.def"
    llvm-dlltool -m i386 -k -d "$work/user32.def" -l "$work/user32.lib"
    subsystem=windows
    set -- -DSHOW_DIALOG
fi
clang "$@" --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_nsis_launch.c" -o "$work/launch.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:"$subsystem" /timestamp:0 \
    /out:"$output" "$work/launch.obj" "$work"/*.lib
