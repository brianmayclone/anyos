#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS VirtualAlloc VirtualFree CreateThread WaitForSingleObject \
    GetExitCodeThread CloseHandle ExitProcess >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_memory_churn.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
    /out:"${1:-memory-churn.exe}" "$work/test.obj" "$work/kernel32.lib"
