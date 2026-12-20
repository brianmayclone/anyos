#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS CreateEventW WaitForSingleObject ExitProcess GetLastError CreateFileW CloseHandle \
    VirtualAlloc VirtualFree ReadFile WriteFile GetFileSizeEx SetFilePointerEx DeleteFileW >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_large_io.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/client.obj" "$work/kernel32.lib"
