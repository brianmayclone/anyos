#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-disk-full.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
here=$(dirname "$0")
build() { # machine of dlltool, target, machine of the linker, entry, output, names
    printf '%s\n' "LIBRARY kernel32.dll" EXPORTS "${@:6}" >"$work/kernel32.def"
    llvm-dlltool -k -m "$1" -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$2" -Os -ffreestanding -fno-builtin -fno-stack-protector \
        -Wall -Wextra -Werror -c "$here/windows_disk_full.c" -o "$work/test.obj"
    lld-link "/machine:$3" /nodefaultlib "/entry:$4" /subsystem:console /timestamp:0 /safeseh:no \
        "/out:$5" "$work/test.obj" "$work/kernel32.lib"
}
build i386 i686-pc-windows-msvc x86 mainCRTStartup "$1" CreateFileW@28 CloseHandle@4 WriteFile@20 SetFilePointerEx@20 SetEndOfFile@4 CopyFileW@12 DeleteFileW@4 GetFileAttributesW@4 GetLastError@0 ExitProcess@4
build i386:x86-64 x86_64-pc-windows-msvc x64 mainCRTStartup "$2" CreateFileW CloseHandle WriteFile SetFilePointerEx SetEndOfFile CopyFileW DeleteFileW GetFileAttributesW GetLastError ExitProcess
