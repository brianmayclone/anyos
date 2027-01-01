#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-second-launch.sh OUT.exe (use a neutral name, e.g. second32.exe)
set -euo pipefail
out=${1:?expected OUT.exe}
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess@4 GetCommandLineW@0 GetModuleFileNameW@12 GetCurrentProcessId@0 \
    GetCurrentProcess@0 CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 CloseHandle@4 \
    CreateNamedPipeW@32 CreateFileW@28 PeekNamedPipe@24 ReadFile@20 WriteFile@20 Sleep@4 \
    OpenMutexW@12 CreateMutexW@12 GetLastError@0 SetLastError@4 OutputDebugStringA@4
library advapi32 OpenProcessToken@12 GetTokenInformation@20
library shell32 ShellExecuteExW@4
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fshort-wchar -fno-builtin \
    -fno-stack-protector -Wall -Wextra -Werror -c "$here/windows_second_launch.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /manifest:no /out:"$out" "$work/test.obj" "$work"/{kernel32,advapi32,shell32}.lib
