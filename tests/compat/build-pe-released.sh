#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-released.sh released.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS ExitProcess VirtualAlloc VirtualFree VirtualQuery CreateThread \
    WaitForSingleObject WaitForMultipleObjects GetCurrentProcess K32GetProcessMemoryInfo GetStdHandle WriteFile \
    GetTickCount64 >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_released.c" -o "$work/released.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/released.obj" "$work/kernel32.lib"
