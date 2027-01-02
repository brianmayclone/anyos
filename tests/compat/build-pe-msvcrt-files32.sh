#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-msvcrt-files32.sh PE32.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' "LIBRARY msvcrt.dll" EXPORTS _findfirst _findnext _wfindfirst _wfindnext _findclose _stati64 _wstati64 _ftime time ctime \
    _putenv getenv __lconv_init _errno __doserrno _mkdir "__mb_cur_max DATA" "__pioinfo DATA" >"$work/msvcrt.def"
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS ExitProcess@4 >"$work/kernel32.def"
for dll in msvcrt kernel32; do llvm-dlltool -k -m i386 -d "$work/$dll.def" -l "$work/$dll.lib"; done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -fshort-wchar -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_msvcrt_files32.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /safeseh:no \
    /out:"$1" "$work/test.obj" "$work/msvcrt.lib" "$work/kernel32.lib"
