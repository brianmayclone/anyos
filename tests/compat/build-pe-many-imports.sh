#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-many-imports.sh OUT.exe OUT.dll: a program that takes 5000 functions
# from one library, as the Python binding of Qt Widgets does, and checks every
# one. The library must stand beside it as many.dll. Exit 0, else 1. PE32+.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
count=5000
{
    for ((i = 0; i < count; ++i)); do echo "__declspec(dllexport) int f$i(void) { return $i; }"; done
} >"$tmp/many.c"
{
    echo '__declspec(dllimport) void ExitProcess(unsigned);'
    for ((i = 0; i < count; ++i)); do echo "__declspec(dllimport) int f$i(void);"; done
    echo 'static int (*const all[])(void) = {'
    for ((i = 0; i < count; ++i)); do echo "f$i,"; done
    echo '};'
    echo "void start(void) { for (int i = 0; i < $count; ++i) if (all[i]() != i) ExitProcess(1); ExitProcess(0); }"
} >"$tmp/test.c"
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess >"$tmp/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
for name in many test; do
    clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -Wno-dll-attribute-on-redeclaration -c "$tmp/$name.c" -o "$tmp/$name.obj"
done
lld-link /dll /noentry /nodefaultlib /out:"$2" /implib:"$tmp/many.lib" "$tmp/many.obj"
lld-link /nodefaultlib /subsystem:console /entry:start /out:"$1" "$tmp/test.obj" "$tmp/many.lib" "$tmp/kernel32.lib"
