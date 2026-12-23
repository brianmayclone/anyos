#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-protected-memory.sh OUTPUT.exe [x64]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
machine=i386 target=i686 link=x86
if [[ ${2:-} == x64 ]]; then machine=i386:x86-64 target=x86_64 link=x64; fi
imports() {
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    if [[ $link == x64 ]]; then sed -i 's/@[0-9]*$//' "$work/$1.def"; fi
    llvm-dlltool -k -m "$machine" -d "$work/$1.def" -l "$work/$1.lib"
}
imports kernel32 ExitProcess@4 GetLastError@0
imports crypt32 CryptProtectMemory@12 CryptUnprotectMemory@12
imports advapi32 SystemFunction040@12 SystemFunction041@12
clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_protected_memory.c" -o "$work/test.obj"
lld-link /machine:"$link" /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work"/{kernel32,crypt32,advapi32}.lib
