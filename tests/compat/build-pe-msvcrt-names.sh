#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-msvcrt-names.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
source=$(dirname "$0")/windows_msvcrt_names.c
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
    -c "$source" -o "$work/test.obj"
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS ExitProcess Sleep TryEnterCriticalSection LeaveCriticalSection >"$work/kernel32.def"
{
    printf '%s\n' "LIBRARY msvcrt.dll" EXPORTS "_timezone DATA" "_daylight DATA" "_tzname DATA"
    llvm-nm --undefined-only "$work/test.obj" | sed -n 's/.*__imp_//p' | grep -vxE "ExitProcess|Sleep|TryEnterCriticalSection|LeaveCriticalSection|_timezone|_daylight|_tzname"
} >"$work/msvcrt.def"
for dll in msvcrt kernel32; do llvm-dlltool -k -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"; done
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work/msvcrt.lib" "$work/kernel32.lib"
