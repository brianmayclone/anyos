#!/bin/sh
# SPDX-License-Identifier: MIT
# build-pe-webbrowser.sh OUTPUT [32]
set -eu
out=${1:?output executable}
bits=${2:-64}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
case $bits in
32) target=i686 machine=x86 def="i386 -k" flags="-mrtd -msse2" ;;
*) target=x86_64 machine=x64 def=i386:x86-64 flags= ;;
esac
library() { # names carry the size of the arguments, for 32-bit programs
    dll=$1
    shift
    [ "$bits" = 32 ] || set -- $(printf '%s\n' "$@" | sed 's/@.*//')
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m $def -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess@4 Sleep@4
library ole32 CoInitialize@4 CoUninitialize@0 CoCreateInstance@20
library oleaut32 SysAllocString@4 SysFreeString@4 SysStringLen@4 SafeArrayCreateVector@12 SafeArrayPutElement@12 \
    SafeArrayDestroy@4
library user32 PeekMessageW@20 DispatchMessageW@4
clang --target=$target-pc-windows-msvc $flags -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_webbrowser.c" -o "$work/test.obj"
lld-link /machine:$machine /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/test.obj" "$work/"*.lib
