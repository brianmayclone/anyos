#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf "%s\n" "LIBRARY kernel32.dll" EXPORTS ExitProcess >"$work/kernel32.def"
printf "%s\n" "LIBRARY api-ms-win-crt-math-l1-1-0.dll" EXPORTS frexp frexpf copysign copysignf modf modff >"$work/math.def"
llvm-dlltool -m i386:x86-64 -d "$work/math.def" -l "$work/math.lib"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_frexp.c" -o "$work/frexp.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/frexp.obj" "$work/math.lib" "$work/kernel32.lib"
