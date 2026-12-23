#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-remote64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess GetCommandLineW CloseHandle GetModuleFileNameW CreateProcessW TerminateProcess WaitForSingleObject \
    GetExitCodeProcess SuspendThread ResumeThread GetLastError SetLastError OpenProcess ReadProcessMemory WriteProcessMemory \
    VirtualQueryEx VirtualProtectEx VirtualAllocEx VirtualFreeEx VirtualAlloc
library ntdll NtQueryInformationProcess
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_remote_memory.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" \
    "$work/kernel32.lib" "$work/ntdll.lib"
