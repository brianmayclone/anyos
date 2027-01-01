#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-crash-report.sh OUTPUT.exe
# 64 bit. Runs with the dbghelp.dll of anyOS, or with the one put beside it.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
library() {
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$tmp/$1.def"
    llvm-dlltool -m i386:x86-64 -d "$tmp/$1.def" -l "$tmp/$1.lib"
}
library kernel32 LoadLibraryA GetModuleHandleA GetProcAddress GetModuleFileNameA GetCurrentProcess GetCurrentThread GetCurrentProcessId \
    GetLastError CreateFileA GetFileSize RtlCaptureContext ExitProcess Sleep SetLastError __chkstk
library msvcrt printf fflush
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-builtin -fno-stack-protector -fshort-wchar -funwind-tables -Wall -Wextra \
    -Werror -c "$(dirname "$0")/windows_crash_report.c" -o "$tmp/main.obj"
lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$tmp/main.obj" "$tmp/kernel32.lib" "$tmp/msvcrt.lib"
