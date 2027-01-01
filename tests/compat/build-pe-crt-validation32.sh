#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-crt-validation32.sh FILE
set -euo pipefail
out=${1:?expected a PE32 output filename}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess@4
library api-ms-win-crt-heap-l1-1-0 _callnewh
library api-ms-win-crt-runtime-l1-1-0 _set_new_handler _invalid_parameter_noinfo _set_invalid_parameter_handler
library api-ms-win-crt-time-l1-1-0 _difftime64
library ucrtbase _errno _query_new_handler _wcsset_s
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_crt_validation32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$out" "$work/client.obj" "$work/"*.lib
