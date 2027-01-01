#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-session-fields.sh PE64.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
while read -r dll names; do
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS $names >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done <<'L'
kernel32 ExitProcess GetModuleHandleW GetStdHandle WriteFile
user32 RegisterClassW CreateWindowExW DefWindowProcW GetWindowTextW SendMessageW SetFocus GetFocus SetTimer GetMessageW TranslateMessage DispatchMessageW
L
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_session_fields.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$1" \
    "$work/test.obj" "$work"/*.lib
