#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-process-handle64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 CreateProcessW GetModuleFileNameW GetCommandLineW WaitForSingleObject CloseHandle CreateEventW SetEvent \
    GetLastError GetExitCodeProcess TerminateProcess GetProcessId GetProcessIdOfThread GetCurrentProcessId GetPriorityClass \
    SetPriorityClass DuplicateHandle CreateFileMappingW MapViewOfFile CreateJobObjectW AssignProcessToJobObject \
    TerminateJobObject ExitProcess
library user32 WaitForInputIdle
library ntdll NtQueryObject
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_process_handle.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" \
    "$work/kernel32.lib" "$work/user32.lib" "$work/ntdll.lib"
