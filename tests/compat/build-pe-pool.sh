#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-pool.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # machine target arch out
    local libs=()
    while read -r dll names; do
        [[ $1 == x64 ]] && names=$(sed 's/@[0-9]*//g' <<<"$names")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $names >"$work/$dll.def"
        llvm-dlltool -m "$3" -k -d "$work/$dll.def" -l "$work/$dll.lib"
        libs+=("$work/$dll.lib")
    done <<'L'
kernel32 ExitProcess@4 CreateEventW@16 SetEvent@4 WaitForSingleObject@8 GetLastError@0 Sleep@4 QueueUserWorkItem@12 CreateThreadpool@4 SetThreadpoolThreadMaximum@8 CloseThreadpool@4 CreateThreadpoolCleanupGroup@0 CloseThreadpoolCleanupGroupMembers@12 CloseThreadpoolCleanupGroup@4 CreateThreadpoolWork@12 SubmitThreadpoolWork@4 WaitForThreadpoolWorkCallbacks@8 CloseThreadpoolWork@4 CreateThreadpoolTimer@12 SetThreadpoolTimer@16 WaitForThreadpoolTimerCallbacks@8 CloseThreadpoolTimer@4 CreateThreadpoolWait@12 SetThreadpoolWait@12 WaitForThreadpoolWaitCallbacks@8 CloseThreadpoolWait@4 SetEventWhenCallbackReturns@8 CreateTimerQueue@0 DeleteTimerQueueEx@8 CreateTimerQueueTimer@28 DeleteTimerQueueTimer@12 GetCurrentProcess@0 SetProcessWorkingSetSize@12 GetProcessWorkingSetSize@12
L
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_pool.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$4" \
        "$work/test.obj" "${libs[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
