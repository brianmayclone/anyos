#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-job-limits.sh OUT64 [OUT32]
set -euo pipefail
out=${1:-job64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(OpenProcess:12 SetProcessMitigationPolicy:12 AddVectoredExceptionHandler:8 TerminateJobObject:8 CreateIoCompletionPort:16
    GetQueuedCompletionStatus:20 Sleep:4 ExitProcess:4 GetCommandLineW:0 CloseHandle:4 GetModuleFileNameW:12
    CreateProcessW:40 WaitForSingleObject:8 GetExitCodeProcess:8 TerminateProcess:8 ResumeThread:4 SetPriorityClass:8
    GetPriorityClass:4 GetThreadPriority:4 SetThreadPriority:8 GetProcessInformation:16 SetProcessInformation:16
    GetProcessMitigationPolicy:16 GetStdHandle:4 GetConsoleMode:8 GetLastError:0 CreateJobObjectW:8 OpenJobObjectW:12
    CreateEventW:16 SetInformationJobObject:16 QueryInformationJobObject:20 AssignProcessToJobObject:8
    InitializeProcThreadAttributeList:16 UpdateProcThreadAttribute:28 DeleteProcThreadAttributeList:4
    VirtualAlloc:16 VirtualFree:12 GlobalAddAtomW:4 GlobalDeleteAtom:4)
user32=(CreateWindowExW:48 GetWindowRect:8 PostMessageW:16)
ntdll=(NtClose:4)
build() { # target, machine, output
    local dll item
    for dll in kernel32 user32 ntdll; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$2" = i386 ]; then echo "${item%:*}@${item#*:}"; else echo "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -k -m "$2" -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$1-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_job_limits.c" -o "$work/test.obj"
    lld-link /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console "/out:$3" "$work/test.obj" "$work"/*.lib
}
build x86_64 i386:x86-64 "$out"
if [ -n "${2:-}" ]; then build i686 i386 "$2"; fi
