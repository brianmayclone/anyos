#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-nt-open-options.sh OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
library() {
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$tmp/$1.def"
    llvm-dlltool -m i386:x86-64 -d "$tmp/$1.def" -l "$tmp/$1.lib"
}
library kernel32 ExitProcess CloseHandle RemoveDirectoryW DeleteFileW GetFileAttributesW
library ntdll NtCreateFile NtOpenFile
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_nt_open_options.c" -o "$tmp/test.obj"
lld-link /machine:x64 /nodefaultlib /subsystem:console /entry:start /out:"$1" \
    "$tmp/test.obj" "$tmp/kernel32.lib" "$tmp/ntdll.lib"
