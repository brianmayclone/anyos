#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-heapthr64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32.dll ExitProcess CreateThread WaitForSingleObject GetExitCodeThread CloseHandle GetProcessHeap HeapAlloc HeapReAlloc HeapFree HeapSize \
    AcquireSRWLockExclusive ReleaseSRWLockExclusive AcquireSRWLockShared ReleaseSRWLockShared
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-vectorize -mllvm -disable-loop-idiom-memset -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_heap_threads.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" \
    "$work/kernel32.dll.lib"
