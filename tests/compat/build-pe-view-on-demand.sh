#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-view-on-demand.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(CreateFileW:28 WriteFile:20 ReadFile:20 SetFilePointer:16 SetEndOfFile:4 CloseHandle:4 DeleteFileW:4
    GetLastError:0 CreateFileMappingW:24 MapViewOfFile:20 UnmapViewOfFile:4 VirtualQuery:12 VirtualProtect:16
    ReadProcessMemory:20 OpenProcess:12 GetCurrentProcessId:0 GetCommandLineW:0 GetModuleFileNameW:12
    CreateProcessW:40 WaitForSingleObject:8 GetExitCodeProcess:8 ExitProcess:4)
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$link" = x86 ]; then printf '%s@%s\n' "${item%:*}" "${item#*:}"; else printf '%s\n' "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$triple" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_view_on_demand.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" "$work/kernel32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 mainCRTStartup "${1:-viewdemand64.exe}"
build i686-pc-windows-msvc i386 x86 mainCRTStartup "${2:-viewdemand32.exe}"
