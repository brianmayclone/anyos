#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build two independent Win64 probes so one unresolved import cannot hide the other.
# Usage: build-pe-winmm-devices.sh JOY.exe WAVE.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    { printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"; printf ' %s\n' "$@"; } > "$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
probe() {
    local output=$1 group=$2
    shift 2
    imports winmm "$@"
    clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        "-D$group" -c "$(dirname "$0")/windows_winmm_devices.c" -o "$work/test.obj"
    lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$output" "$work/test.obj" "$work"/*.lib
}
imports kernel32 ExitProcess OutputDebugStringA
probe "$1" JOYSTICK joyGetNumDevs joyGetDevCapsA joyGetDevCapsW joyGetPos joyGetPosEx
probe "$2" CAPTURE waveInGetNumDevs waveInGetDevCapsA waveInGetDevCapsW waveInGetPosition waveInMessage
