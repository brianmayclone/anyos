#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-dialog-controls.sh [OUT64]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf 'LIBRARY kernel32.dll\nEXPORTS\nExitProcess\n' >"$work/kernel32.def"
printf 'LIBRARY ole32.dll\nEXPORTS\nCoInitializeEx\nCoCreateInstance\nCoTaskMemFree\n' >"$work/ole32.def"
for dll in kernel32 ole32; do llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"; done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin \
    -Wall -Wextra -Werror -Wno-deprecated-non-prototype -Wno-strict-prototypes \
    -c "$(dirname "$0")/windows_dialog_controls.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"${1:-dialogcontrols64.exe}" \
    "$work/test.obj" "$work/kernel32.lib" "$work/ole32.lib"
