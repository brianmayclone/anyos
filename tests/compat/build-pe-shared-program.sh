#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-shared-program.sh moves|fixed OUTPUT
# "fixed" has no relocations and an address of its own.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
case $1 in
    moves) base=0x140000000; link=(/dynamicbase) ;;
    fixed) base=0x150000000; link=(/fixed) ;;
    *) exit 2 ;;
esac
{
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS
    printf ' %s\n' GetModuleFileNameW GetCommandLineW CreateProcessW CreateEventW SetEvent WaitForSingleObject \
        GetExitCodeProcess GlobalMemoryStatusEx CopyFileW DeleteFileW GetTempPathW CreateFileW SetFilePointerEx \
        ReadFile WriteFile CloseHandle GetModuleHandleW ExitProcess
} >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror "-DBASE=$base" \
    -c "$(dirname "$0")/windows_shared_program.c" -o "$work/test.obj"
lld-link /machine:x64 "/base:$base" "${link[@]}" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    "/out:$2" "$work/test.obj" "$work/kernel32.lib"
