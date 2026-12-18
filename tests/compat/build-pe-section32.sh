#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS CreateFileW@28 DeleteFileW@4 CloseHandle@4 GetLastError@0 \
    GetErrorMode@0 SetErrorMode@4 GetCurrentProcessId@0 GetProcessId@4 DuplicateHandle@28 \
    CreateEventW@16 CreateMutexExW@16 ReleaseMutex@4 SetEvent@4 \
    GetCommandLineW@0 CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 \
    GetHandleInformation@8 SetHandleInformation@12 GetModuleFileNameW@12 \
    WriteFile@20 ReadFile@20 SetFilePointer@16 CreateFileMappingW@24 MapViewOfFile@20 \
    UnmapViewOfFile@4 FlushViewOfFile@8 ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS OpenProcessToken@12 >"$work/advapi32.def"
llvm-dlltool -m i386 -k -d "$work/advapi32.def" -l "$work/advapi32.lib"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_section32.c" -o "$work/section.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/section.obj" "$work/kernel32.lib" "$work/advapi32.lib"
