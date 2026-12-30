#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-other-command-line.sh PE32.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
exports() { # DLL NAME@BYTES...
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    llvm-dlltool -k -m i386 -d "$work/$1.def" -l "$work/$1.lib"
}
exports ntdll NtQueryInformationProcess@20
exports kernel32 ReadProcessMemory@20 CreateProcessW@40 GetCommandLineW@0 OpenProcess@12 TerminateProcess@8 WaitForSingleObject@8 \
    CloseHandle@4 GetLastError@0 Sleep@4 ExitProcess@4
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_other_command_line.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /safeseh:no \
    /out:"$1" "$work/test.obj" "$work/ntdll.lib" "$work/kernel32.lib"
