#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetModuleFileNameW@12 GetCommandLineW@0 \
    GetTempPathW@8 GetTempPathA@8 GetEnvironmentVariableW@12 ExpandEnvironmentStringsW@12 \
    SetEnvironmentVariableW@8 GetTempFileNameW@16 DeleteFileW@4 CreateProcessW@40 \
    WaitForSingleObject@8 GetExitCodeProcess@8 CloseHandle@4 >"$work/kernel32.def"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_temp32.c" -o "$work/temp.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
    "$work/temp.obj" "$work/kernel32.lib"
