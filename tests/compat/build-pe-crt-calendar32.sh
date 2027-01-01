#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-crt-calendar32.sh OUTDIR (calendar32.exe)
set -euo pipefail
out=${1:?expected an output directory}
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess@4
library api-ms-win-crt-runtime-l1-1-0 _set_invalid_parameter_handler _errno
library api-ms-win-crt-time-l1-1-0 _difftime64 __timezone __dstbias __daylight __tzname _tzset _Getdays _W_Getmonths _Gettnames _Wcsftime
library api-ms-win-crt-filesystem-l1-1-0 _wchdir _chdir
library api-ms-win-crt-heap-l1-1-0 free
library api-ms-win-crt-math-l1-1-0 nan nanf
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fshort-wchar -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_crt_calendar32.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no \
    "/out:$out/calendar32.exe" "$work/test.obj" "$work"/*.lib
