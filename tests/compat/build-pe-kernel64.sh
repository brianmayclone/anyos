#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-kernel64.sh OUT.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src=$(dirname "$0")/windows_kernel64.c
crt="nextafter nextafterf nearbyint scalbn lrint _ldclass"
names=$(sed -n 's/^API([^)]*)*)* *\([A-Za-z_0-9]*\)(.*/\1/p' "$src")
{ echo "LIBRARY kernel32.dll"; echo EXPORTS; for n in $names; do [[ " $crt " == *" $n "* ]] || echo "$n"; done; } >"$work/kernel32.def"
{ echo "LIBRARY ucrtbase.dll"; echo EXPORTS; printf '%s\n' $crt; } >"$work/ucrtbase.def"
for dll in kernel32 ucrtbase; do llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"; done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
    -c "$src" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/test.obj" "$work"/{kernel32,ucrtbase}.lib
