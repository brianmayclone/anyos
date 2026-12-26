#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-shell-ansi64.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$1.def" -l "$work/$1.lib"
}
library kernel32 ExitProcess CreateFileW CloseHandle DeleteFileW RemoveDirectoryW GetFileAttributesW GetTempPathW \
    GetModuleFileNameA SetCurrentDirectoryW
library advapi32 RegCreateKeyExW RegSetValueExW RegCloseKey RegDeleteTreeW
library shell32 FindExecutableW FindExecutableA SHGetFileInfoA ExtractIconA SHCreateDirectoryExA SHIsFileAvailableOffline
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_shell_ansi64.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work"/{kernel32,advapi32,shell32}.lib
