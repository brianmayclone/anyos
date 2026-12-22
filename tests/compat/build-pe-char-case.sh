#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src=$(dirname "$0")/windows_char_case.c
python3 "$(dirname "$0")/../../libs/libwxecore/win32/nls.py" "$work/nls.inc"
for flags in -D_M_IX86 -D_M_X64; do
    cc -std=c11 -O2 -ffunction-sections -fdata-sections -fshort-wchar -Wl,--gc-sections \
        "$flags" -I"$work" "$src" -o "$work/check"
    "$work/check"
done
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS CharUpperA@4 CharLowerA@4 >"$work/user32.def"
for dll in kernel32 user32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$src" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work/kernel32.lib" "$work/user32.lib"
