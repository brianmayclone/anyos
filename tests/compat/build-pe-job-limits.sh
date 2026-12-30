#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-job64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
library ntdll NtClose
library kernel32 OpenProcess SetProcessMitigationPolicy AddVectoredExceptionHandler TerminateJobObject CreateIoCompletionPort GetQueuedCompletionStatus Sleep ExitProcess GetCommandLineW CloseHandle GetModuleFileNameW CreateProcessW WaitForSingleObject \
    GetExitCodeProcess TerminateProcess ResumeThread SetPriorityClass GetPriorityClass GetThreadPriority SetThreadPriority GetProcessInformation SetProcessInformation GetProcessMitigationPolicy GetStdHandle GetConsoleMode GetLastError CreateJobObjectW OpenJobObjectW CreateEventW SetInformationJobObject \
    QueryInformationJobObject AssignProcessToJobObject InitializeProcThreadAttributeList UpdateProcThreadAttribute \
    DeleteProcThreadAttributeList VirtualAlloc VirtualFree GlobalAddAtomW GlobalDeleteAtom
library user32 CreateWindowExW GetWindowRect PostMessageW
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_job_limits.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" \
    "$work/kernel32.lib" "$work/ntdll.lib" "$work/user32.lib"
