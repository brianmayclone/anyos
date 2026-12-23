#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-webservices.sh SOURCE.c PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$1.def" -l "$work/$1.lib"
}
imports kernel32 ExitProcess CreateEventW SetEvent WaitForSingleObject
imports webservices $(grep -oE '^IMPORT [a-z]+ Ws[A-Za-z0-9]+' "$1" | sed 's/.* //' | sort -u)
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -Wall -Wextra -Werror -c "$1" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
    /out:"$2" "$work/test.obj" "$work"/{kernel32,webservices}.lib
