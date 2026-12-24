#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build the PE32+ class name test without a Windows SDK.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 ExitProcess GetModuleHandleW
imports user32 CreateWindowExW CreateDialogIndirectParamW DestroyWindow GetClassNameA GetClassNameW RealGetWindowClassW
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -mno-stack-arg-probe \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_class_name.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/test.obj" "$work"/*.lib
