#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-unsized-dialog.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$1.def" -l "$work/$1.lib"
}
imports user32 RegisterClassExW UnregisterClassW CreateWindowExW CreateWindowExA DestroyWindow SetWindowPos ShowWindow \
    IsWindowVisible GetClientRect GetParent DefWindowProcW SendMessageW GetWindowTextW
imports kernel32 GetLastError GetModuleHandleW ExitProcess
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_unsized_dialog.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work/kernel32.lib" "$work/user32.lib"
