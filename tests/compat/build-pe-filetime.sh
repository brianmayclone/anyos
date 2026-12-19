#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetTempPathW GetTempPath2W GetSystemTimeAsFileTime GetSystemTimePreciseAsFileTime GetTempFileNameW CreateFileW WriteFile CloseHandle DeleteFileW ExitProcess GetLastError GetFileTime CompareFileTime SetFileTime GetFileInformationByHandle >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_filetime.c" -o "$work/filetime.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/filetime.obj" "$work/kernel32.lib"
