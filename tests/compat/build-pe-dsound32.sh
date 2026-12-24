#!/bin/sh
# SPDX-License-Identifier: MIT
# Usage: build-pe-dsound32.sh OUT.exe [static]
# Run the PE32 probe in WXE with an audio device. Expect exit 0.
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryA@4 GetProcAddress@8 \
    CreateEventA@16 WaitForSingleObject@8 Sleep@4 GetTickCount@0 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS GetDesktopWindow@0 >"$work/user32.def"
printf '%s\n' 'LIBRARY ole32.dll' EXPORTS CoInitialize@4 CoUninitialize@0 CoCreateInstance@20 >"$work/ole32.def"
# DSOUND ordinal 11
printf '%s\n' 'LIBRARY dsound.dll' EXPORTS 'DirectSoundCreate8@12 @11 NONAME' >"$work/dsound.def"
for dll in kernel32 user32 ole32 dsound; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
set -- ${2:+-DSTATIC_IMPORT}
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror "$@" -c "$(dirname "$0")/windows_dsound32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
