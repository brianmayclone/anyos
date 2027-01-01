#!/bin/sh
# SPDX-License-Identifier: MIT
# Usage: build-pe-sound-filters32.sh OUT.exe
# Run the PE32 probe in WXE with an audio device. Expect exit 0.
# tone.mp3 is a generated 1000 Hz sine, two seconds, 32 kbit/s mono.
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetStdHandle@4 \
    CreateFileW@28 WriteFile@20 CloseHandle@4 DeleteFileW@4 GetTempPathW@8 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY ole32.dll' EXPORTS CoInitialize@4 CoCreateInstance@20 CoTaskMemFree@4 >"$work/ole32.def"
for dll in kernel32 ole32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
here=$(dirname "$0")
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -Wa,-I"$here" -c "$here/windows_sound_filters32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
