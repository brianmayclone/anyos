#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-timer-name.sh OUT32 OUT64 (absolute paths)
set -euo pipefail
dlls='kernel32'
kernel32=(ExitProcess:4 CreateWaitableTimerW:12 CreateWaitableTimerA:12 OpenWaitableTimerW:12 SetWaitableTimer:24 CloseHandle:4 WaitForSingleObject:8 GetLastError:0 GetModuleFileNameW:12 GetCommandLineW:0 CreateProcessW:40 GetExitCodeProcess:8 Sleep:4 GetTickCount:0
    CancelWaitableTimer:4 OpenFileMappingW:12 MapViewOfFile:20 GetCurrentProcessId:0 UnmapViewOfFile:4)
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # target, machine, output
    local dll item
    for dll in $dlls; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$2" = i386 ]; then echo "${item%:*}@${item#*:}"; else echo "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -k -m "$2" -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$1-pc-windows-msvc" -Os -ffreestanding -fshort-wchar -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c windows_timer_name.c -o "$work/t.obj"
    lld-link /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console "/out:$3" "$work/t.obj" "$work"/*.lib
}
build i686 i386 "$1"
build x86_64 i386:x86-64 "$2"
