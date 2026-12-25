#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build the probe for waveOut: build-pe-waveout.sh PE32+.exe PE32.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() { # DLL NAME@BYTES...
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -k -m i386 -d "$work/$dll.def" -l "$work/$dll.32.lib"
    sed -i 's/@.*//' "$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.64.lib"
}
imports kernel32 ExitProcess@4 CreateEventW@16 WaitForSingleObject@8 Sleep@4
imports winmm waveOutGetNumDevs@0 waveOutGetDevCapsA@12 waveOutGetDevCapsW@12 waveOutOpen@24 waveOutClose@4 \
    waveOutReset@4 waveOutPause@4 waveOutRestart@4 waveOutPrepareHeader@12 waveOutUnprepareHeader@12 \
    waveOutWrite@12 waveOutGetPosition@12 waveOutSetVolume@8 waveOutGetVolume@8
build() { # OUT WIDTH TRIPLE MACHINE [LINKER OPTION]
    clang --target="$3-pc-windows-msvc" -O2 -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_waveout.c" -o "$work/test$2.obj"
    lld-link "/machine:$4" /nodefaultlib /entry:mainCRTStartup /subsystem:console "${@:5}" /out:"$1" \
        "$work/test$2.obj" "$work"/*."$2".lib
}
build "$1" 64 x86_64 x64
build "$2" 32 i686 x86 /safeseh:no
