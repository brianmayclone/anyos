#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-crt-format32.sh OUTPUT.exe
set -euo pipefail
out=${1:?expected a PE32 output path}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 DeleteFileA@4 GetModuleHandleA@4 GetProcAddress@8 >"$work/k.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
printf '%s\n' 'LIBRARY msvcrt.dll' EXPORTS swprintf vswprintf _filbuf _flsbuf '_sys_errlist DATA' '_sys_nerr DATA' >"$work/msvcrt.def"
llvm-dlltool -m i386 -d "$work/msvcrt.def" -l "$work/msvcrt.lib"
imports() {
    local set=$1
    shift
    printf '%s\n' "LIBRARY api-ms-win-crt-$set-l1-1-0.dll" EXPORTS "$@" >"$work/$set.def"
    llvm-dlltool -m i386 -d "$work/$set.def" -l "$work/$set.lib"
}
imports stdio __stdio_common_vswprintf_p __stdio_common_vsprintf_p __stdio_common_vfprintf_s __stdio_common_vfwprintf_s fopen fread fclose
imports runtime __sys_errlist __sys_nerr _errno _set_invalid_parameter_handler
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_crt_format32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$out" "$work/client.obj" "$work"/*.lib
