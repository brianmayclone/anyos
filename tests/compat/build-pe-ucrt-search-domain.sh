#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-ucrt-search-domain.sh OUT64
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
library kernel32 ExitProcess CreateThread CreateEventW SetEvent WaitForSingleObject CloseHandle SetLastError GetLastError
library ucrtbase _errno sqrt _wfindfirst64 _wfindnext64 _findclose
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_ucrt_search_domain.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/client.obj" "$work/"*.lib
