#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-calendar-threads.sh TIME_API_EXE UCRT_EXE
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess CreateEventW SetEvent CreateThread WaitForSingleObject GetExitCodeThread CloseHandle
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_calendar_threads.c" -o "$work/client.obj"
for dll in api-ms-win-crt-time-l1-1-0 ucrtbase; do
    library "$dll" _gmtime64 _localtime64
    lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
        "$work/client.obj" "$work/kernel32.lib" "$work/$dll.lib"
    shift
done
