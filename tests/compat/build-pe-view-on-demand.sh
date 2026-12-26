#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-view-on-demand.sh [DIRECTORY]
# Makes viewdemand, viewrace and viewimages, each as NAME64.exe and NAME32.exe.
set -euo pipefail
source=$(dirname "$0") target=${1:-.}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(CreateFileW:28 WriteFile:20 ReadFile:20 SetFilePointer:16 SetEndOfFile:4 GetFileSize:8 CloseHandle:4
    DeleteFileW:4 MoveFileExW:12 FindFirstFileW:8 FindNextFileW:8 FindClose:4 GetLastError:0 CreateFileMappingW:24
    MapViewOfFile:20 UnmapViewOfFile:4 VirtualQuery:12 VirtualProtect:16 VirtualAlloc:16 VirtualFree:12
    ReadProcessMemory:20 WriteProcessMemory:20 OpenProcess:12 GetCurrentProcessId:0 GetCommandLineW:0
    GetModuleFileNameW:12 CreateProcessW:40 TerminateProcess:8 GetExitCodeProcess:8 CreateThread:24 CreateEventW:16
    SetEvent:4 WaitForSingleObject:8 GetTickCount:0 Sleep:4 GetStdHandle:4 ExitProcess:4)
build() {
    local triple=$1 machine=$2 link=$3 bits=$4 item part
    {
        printf 'LIBRARY kernel32.dll\nEXPORTS\n'
        for item in "${kernel32[@]}"; do
            if [ "$link" = x86 ]; then printf '%s@%s\n' "${item%:*}" "${item#*:}"; else printf '%s\n' "${item%:*}"; fi
        done
    } >"$work/kernel32.def"
    llvm-dlltool -m "$machine" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    for part in on_demand:viewdemand race:viewrace images:viewimages; do
        clang --target="$triple" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin -Wall -Wextra -Werror \
            -c "$source/windows_view_${part%:*}.c" -o "$work/test.obj"
        lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console \
            /out:"$target/${part#*:}$bits.exe" "$work/test.obj" "$work/kernel32.lib"
    done
}
build x86_64-pc-windows-msvc i386:x86-64 x64 64
build i686-pc-windows-msvc i386 x86 32
