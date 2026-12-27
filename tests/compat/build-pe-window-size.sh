#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY user32.dll' EXPORTS RegisterClassW CreateWindowExW DefWindowProcW SetWindowPos \
    GetWindowRect GetClientRect DestroyWindow GetSystemMetrics AdjustWindowRectEx ClientToScreen >"$work/user32.def"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess >"$work/kernel32.def"
for dll in user32 kernel32; do llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"; done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_window_size.c" -o "$work/window_size.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work"/window_size.obj "$work"/{user32,kernel32}.lib
