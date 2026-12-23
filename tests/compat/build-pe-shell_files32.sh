#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    llvm-dlltool -m i386 -k -d "$work/$1.def" -l "$work/$1.lib"
}
library kernel32 CreateFileA@28 GetFileAttributesA@4 GetLastError@0 SetFileAttributesA@8 WriteFile@20 CloseHandle@4 \
    GetFileSize@8 GetACP@0 GetCurrentProcess@0 WaitForSingleObject@8 GetModuleFileNameA@12 GetCommandLineA@0 ExitProcess@4
library user32 CreateMenu@0 DestroyMenu@4 SetMenu@8 GetMenu@4 CreateWindowExA@48 DestroyWindow@4 CharToOemA@8 \
    OemToCharA@8 CharToOemBuffA@12
library shell32 SHFileOperationA@4 SHCreateDirectoryExA@12 ShellExecuteExA@4
library advapi32 OpenProcessToken@12 LookupPrivilegeValueA@12 AdjustTokenPrivileges@24
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_shell_files32.c" -o "$work/probe.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
    "$work/probe.obj" "$work"/{kernel32,user32,shell32,advapi32}.lib
