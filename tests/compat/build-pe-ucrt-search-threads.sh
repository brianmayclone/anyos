#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-ucrt-search-threads.sh OUT64
set -euo pipefail
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess CreateThread WaitForSingleObject CloseHandle SetLastError GetLastError FindFirstFileW FindNextFileW FindClose
library ucrtbase _errno __p__commode _configure_narrow_argv _configure_wide_argv _get_stream_buffer_pointers _wfindfirst64 _wfindnext64 _findclose
library msvcrt _lock _unlock
library api-ms-win-crt-private-l1-1-0 _o__errno _o___p__commode
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_ucrt_search_threads.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/client.obj" "$work/"*.lib
