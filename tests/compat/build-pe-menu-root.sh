#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-menu-root.sh FILE
set -euo pipefail
out=${1:?expected a PE32+ output filename}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 ExitProcess GetModuleFileNameW GetCommandLineW GetFileAttributesW \
    GetLastError CreateDirectoryW RemoveDirectoryW DeleteFileW
imports shell32 SHGetFolderPathW
imports ole32 CoInitializeEx CoCreateInstance CoUninitialize
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_menu_root.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$out" "$work/test.obj" "$work"/{kernel32,ole32,shell32}.lib
