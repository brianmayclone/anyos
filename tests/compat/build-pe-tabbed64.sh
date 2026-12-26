#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-tabbed64.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$1.def" -l "$work/$1.lib"
}
library kernel32 ExitProcess
library gdi32 CreateCompatibleDC CreateCompatibleBitmap SelectObject GetPixel PatBlt GetTextExtentPoint32W GetTextMetricsW
library user32 GetDC TabbedTextOutW TabbedTextOutA GetTabbedTextExtentW GetTabbedTextExtentA VkKeyScanA VkKeyScanW \
    CreateIcon GetIconInfo DestroyIcon
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_tabbed64.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work"/{kernel32,gdi32,user32}.lib
