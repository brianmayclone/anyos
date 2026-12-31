#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-crt-wide-stream32.sh OUTPUT.exe
set -euo pipefail
out=${1:?expected a PE32 output path}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 DeleteFileA@4 >"$work/k.def"
printf '%s\n' 'LIBRARY api-ms-win-crt-stdio-l1-1-0.dll' EXPORTS fputwc fgetwc ungetwc freopen_s freopen \
    putc fseek ftell _fileno _commit putchar getchar __acrt_iob_func fopen fflush feof fclose \
    _fdopen _sopen_s _chsize _read _lseek _close >"$work/io.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
llvm-dlltool -m i386 -d "$work/io.def" -l "$work/io.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_crt_wide_stream32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$out" "$work/client.obj" "$work/k.lib" "$work/io.lib"
