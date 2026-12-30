#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetCommandLineW GetModuleHandleW GetModuleFileNameW CreateProcessW \
    OpenProcess TerminateProcess CloseHandle Sleep GetLastError ExitProcess K32EnumProcessModules \
    K32GetModuleInformation K32GetModuleBaseNameA K32GetModuleBaseNameW K32GetModuleFileNameExW >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
printf '%s\n' 'LIBRARY psapi.dll' EXPORTS GetModuleBaseNameA >"$work/psapi.def"
llvm-dlltool -m i386:x86-64 -d "$work/psapi.def" -l "$work/psapi.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_process_modules.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/test.obj" "$work/kernel32.lib" "$work/psapi.lib"
