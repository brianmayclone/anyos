#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-nt-process32.sh PE32.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
exports() { # DLL NAME@BYTES...
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    llvm-dlltool -k -m i386 -d "$work/$1.def" -l "$work/$1.lib"
}
exports ntdll NtAllocateVirtualMemory@24 NtProtectVirtualMemory@20 NtFreeVirtualMemory@16 NtQueryVirtualMemory@24 \
    ZwReadVirtualMemory@20 NtWriteVirtualMemory@20 NtQueryInformationProcess@20 NtSetInformationThread@16 NtDelayExecution@8 \
    NtCreateSection@28 NtMapViewOfSection@40 NtUnmapViewOfSection@8 NtQuerySection@20
exports kernel32 GetCurrentProcessId@0 OpenProcess@12 GetModuleHandleA@4 VirtualQueryEx@16 K32GetModuleInformation@16 \
    GetTickCount@0 CheckRemoteDebuggerPresent@8 ExitProcess@4 K32GetMappedFileNameA@16
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_nt_process32.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /safeseh:no \
    /out:"$1" "$work/test.obj" "$work/ntdll.lib" "$work/kernel32.lib"
