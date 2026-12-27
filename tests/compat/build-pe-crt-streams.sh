#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-crtstr64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess GetCommandLineA CreateRemoteThread GetCurrentProcess WaitForSingleObject GetExitCodeThread
library api-ms-win-crt-stdio-l1-1-0 _wfopen fclose fputs fgetc __stdio_common_vfscanf setbuf _getmaxstdio _setmaxstdio _getcwd
library api-ms-win-crt-runtime-l1-1-0 _errno perror __p__wpgmptr
library api-ms-win-crt-process-l1-1-0 _spawnv _spawnvp _execl
library api-ms-win-crt-convert-l1-1-0 mbrtowc
library api-ms-win-crt-string-l1-1-0 mbrlen
library api-ms-win-crt-filesystem-l1-1-0 _wremove
library api-ms-win-crt-heap-l1-1-0 free
library api-ms-win-crt-locale-l1-1-0 setlocale
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_crt_streams.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" "$work"/*.lib
