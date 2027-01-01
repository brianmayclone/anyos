#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-crt-time-math32.sh OUTPUT.exe
set -euo pipefail
out=${1:?expected a PE32 output path}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 >"$work/k.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
imports() {
    local set=$1
    shift
    printf '%s\n' "LIBRARY api-ms-win-crt-$set-l1-1-0.dll" EXPORTS "$@" >"$work/$set.def"
    llvm-dlltool -m i386 -d "$work/$set.def" -l "$work/$set.lib"
}
imports math _ldtest
imports time _mkgmtime64
imports runtime _get_errno _set_errno
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_crt_time_math32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$out" "$work/client.obj" "$work"/*.lib
