#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetLastError SetThreadStackGuarantee GetProcessHeap HeapAlloc HeapFree HeapSize IsBadReadPtr IsBadWritePtr VirtualAlloc VirtualFree VirtualQuery VirtualProtect DiscardVirtualMemory CreateFileMappingW MapViewOfFile UnmapViewOfFile DuplicateHandle CloseHandle ExitProcess >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
printf '%s\n' 'LIBRARY ntdll.dll' EXPORTS NtQuerySection ZwQuerySection >"$work/ntdll.def"
llvm-dlltool -m i386:x86-64 -d "$work/ntdll.def" -l "$work/ntdll.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_reserve.c" -o "$work/reserve.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/reserve.obj" "$work/kernel32.lib" "$work/ntdll.lib"
