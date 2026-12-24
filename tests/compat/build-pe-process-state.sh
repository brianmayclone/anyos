#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-process-state64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess GetLastError CloseHandle CreateEventW SetEvent CreateNamedPipeW CreateFileW ReadFile \
    WriteFile K32EmptyWorkingSet QueryProcessCycleTime K32GetPerformanceInfo PowerCreateRequest PowerSetRequest \
    PowerClearRequest GetOverlappedResultEx RegisterApplicationRestart UnregisterApplicationRestart \
    GetApplicationRestartSettings
library ucrtbase wcstombs_s
library ws2_32 WSAAddressToStringW WSAStringToAddressW WSAGetLastError
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_process_state.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" \
    "$work/kernel32.lib" "$work/ucrtbase.lib" "$work/ws2_32.lib"
