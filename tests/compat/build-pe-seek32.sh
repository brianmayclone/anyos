#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS CreateFileA@28 CreateFileW@28 GetLastError@0 DeleteFileW@4 SetFilePointerEx@20 SetEndOfFile@4 FlushFileBuffers@4 GetFileSizeEx@8 CloseHandle@4 DuplicateHandle@28 ReadFile@20 SetLastError@4 ExitProcess@4 >"$work/kernel32.def"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_seek32.c" -o "$work/seek.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/seek.obj" "$work/kernel32.lib"
