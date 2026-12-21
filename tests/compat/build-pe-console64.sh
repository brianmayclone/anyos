#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetModuleHandleW SleepEx GetTickCount ExitProcess GetLastError SetConsoleCtrlHandler GetStdHandle WriteConsoleW >"$work/kernel32.def"
printf '%s\n' 'LIBRARY shlwapi.dll' EXPORTS PathCanonicalizeA PathFindExtensionW PathRemoveExtensionW PathAppendW PathRemoveFileSpecW PathCombineW UrlUnescapeA PathCommonPrefixW PathFindFileNameW >"$work/shlwapi.def"
for dll in kernel32 shlwapi; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_console64.c" -o "$work/console.obj"
lld-link /machine:x64 /base:0x400000 /dynamicbase /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$1" "$work/console.obj" "$work/kernel32.lib" "$work/shlwapi.lib"
