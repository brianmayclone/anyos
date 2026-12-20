#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS GetDesktopWindow@0 GetWindowRect@8 GetClientRect@8 IsWindowVisible@4 \
    MonitorFromRect@8 MonitorFromWindow@8 MonitorFromPoint@12 GetMonitorInfoA@8 GetMonitorInfoW@8 GetSystemMetrics@4 SystemParametersInfoW@16 >"$work/user32.def"
for dll in kernel32 user32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_monitor32.c" -o "$work/user32.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/user32.obj" "$work/kernel32.lib" "$work/user32.lib"
