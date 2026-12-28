#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-createfile2.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
here=$(dirname "$0")
build() { # machine of dlltool, target, machine of the linker, entry, output, names
    printf '%s\n' "LIBRARY kernel32.dll" EXPORTS "${@:6}" >"$work/kernel32.def"
    llvm-dlltool -k -m "$1" -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$2" -Os -ffreestanding -fno-builtin -fno-stack-protector \
        -Wall -Wextra -Werror -c "$here/windows_createfile2.c" -o "$work/test.obj"
    lld-link "/machine:$3" /nodefaultlib "/entry:$4" /subsystem:console /timestamp:0 /safeseh:no \
        "/out:$5" "$work/test.obj" "$work/kernel32.lib"
}
build i386 i686-pc-windows-msvc x86 mainCRTStartup "$1" CreateFile2@20 CloseHandle@4 WriteFile@20 SetFileInformationByHandle@16 \
    CreateSymbolicLinkW@12 SetFileAttributesW@8 GetFileAttributesW@4 GetHandleInformation@8 DeleteFileW@4 GetLastError@0 ExitProcess@4
build i386:x86-64 x86_64-pc-windows-msvc x64 mainCRTStartup "$2" CreateFile2 CloseHandle WriteFile SetFileInformationByHandle \
    CreateSymbolicLinkW SetFileAttributesW GetFileAttributesW GetHandleInformation DeleteFileW GetLastError ExitProcess
