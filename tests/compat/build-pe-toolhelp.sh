#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess CreateThread WaitForSingleObject CloseHandle SetEvent CreateEventW \
    GetCurrentThreadId GetCurrentProcessId GetLastError CreateToolhelp32Snapshot Thread32First Thread32Next Process32FirstW Process32NextW \
    GetModuleHandleW GetModuleFileNameW GetProcessHeap Module32FirstW Module32NextW Module32First Heap32ListFirst Heap32ListNext >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
printf '%s\n' 'LIBRARY psapi.dll' EXPORTS EnumProcesses >"$work/psapi.def"
llvm-dlltool -m i386:x86-64 -d "$work/psapi.def" -l "$work/psapi.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_toolhelp.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/client.obj" "$work/kernel32.lib" "$work/psapi.lib"
