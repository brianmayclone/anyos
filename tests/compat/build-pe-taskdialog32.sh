#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build the unattended PE32 task dialog probe without a Windows SDK.
set -euo pipefail
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 ExitProcess@4 LoadLibraryW@4 GetProcAddress@8
imports user32 SendMessageW@16 PostMessageW@16 IsWindow@4 IsWindowVisible@4 GetDlgItem@8
imports comctl32 'TaskDialogIndirect@16 @345 NONAME'
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_taskdialog32.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no \
    /out:"$out" "$work/test.obj" "$work"/*.lib
