#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-mdi64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src=$(dirname "$0")/windows_mdi64.c
clang --target=x86_64-pc-windows-msvc -ffreestanding -fshort-wchar -fno-stack-protector -O1 \
    -Wall -Wextra -Werror -c "$src" -o "$work/probe.obj"
lib() {
    { echo "LIBRARY $1.dll"; echo EXPORTS; tr ' ' '\n' <<< "$2"; } > "$work/$1.def"
    lld-link /lib /machine:x64 "/def:$work/$1.def" "/out:$work/$1.lib"
}
lib kernel32 "ExitProcess GetLastError"
lib user32 "CreateWindowExW CreateMDIWindowW RegisterClassExW DefFrameProcW DefMDIChildProcW SendMessageW \
SendMessageTimeoutW GetClientRect GetWindowRect GetWindowInfo IsWindow IsZoomed ShowWindow DestroyWindow SetWindowPos \
GetWindowLongW SetMenu DestroyMenu InSendMessage GetParent GetMenu CreateMenu SetFocus GetFocus"
lld-link /nodefaultlib /entry:start /subsystem:windows /timestamp:0 "/out:$out" \
    "$work/probe.obj" "$work/kernel32.lib" "$work/user32.lib"
