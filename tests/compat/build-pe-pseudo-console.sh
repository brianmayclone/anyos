#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-pseudo-console.sh OUT64.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names=$(sed -n 's/^API .*[ *]\([A-Z][A-Za-z0-9]*\)(.*/\1/p' "$(dirname "$0")/windows_pseudo_console.c")
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS $names >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_pseudo_console.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work/kernel32.lib"
