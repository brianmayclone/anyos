#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS InterlockedIncrement@4 InterlockedDecrement@4 InterlockedExchange@8 InterlockedCompareExchange@12 \
    LoadLibraryA@4 GetProcAddress@8 HeapCreate@12 HeapDestroy@4 HeapAlloc@12 HeapFree@12 \
    HeapReAlloc@16 HeapSize@12 SetHandleCount@4 GetLogicalDrives@0 \
    GetLogicalDriveStringsA@8 GetLogicalDriveStringsW@8 GetProcessHeap@0 HeapSetInformation@16 \
    QueryDosDeviceW@12 QueryDosDeviceA@12 GetErrorMode@0 SetErrorMode@4 GetLastError@0 ExitProcess@4 >"$work/kernel32.def"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS CharUpperW@4 CharLowerW@4 >"$work/user32.def"
llvm-dlltool -m i386 -k -d "$work/user32.def" -l "$work/user32.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_heap32.c" -o "$work/heap.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/heap.obj" "$work/kernel32.lib" "$work/user32.lib"
