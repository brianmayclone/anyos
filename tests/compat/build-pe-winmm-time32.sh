#!/bin/sh
# SPDX-License-Identifier: MIT
# Run the resulting PE32 console executable in WXE. Expect exit 0.
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetTickCount@0 Sleep@4 \
    LoadLibraryA@4 GetProcAddress@8 FreeLibrary@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY winmm.dll' EXPORTS timeGetTime@0 timeGetDevCaps@8 timeBeginPeriod@4 timeEndPeriod@4 >"$work/winmm.def"
for dll in kernel32 winmm; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_winmm_time32.c" -o "$work/main.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/main.obj" "$work/kernel32.lib" "$work/winmm.lib"
