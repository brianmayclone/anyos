#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetTempPathA@8 GetTempFileNameA@16 \
    CreateFileA@28 WriteFile@20 ReadFile@20 CloseHandle@4 DeleteFileA@4 GetFileAttributesA@4 \
    GetLastError@0 MoveFileA@8 MoveFileExA@12 MoveFileWithProgressA@20 >"$work/kernel32.def"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_movefile32.c" -o "$work/movefile.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
    "$work/movefile.obj" "$work/kernel32.lib"
