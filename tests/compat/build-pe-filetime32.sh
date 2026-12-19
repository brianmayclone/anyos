#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetTempPathW@8 GetTempPath2W@8 GetSystemTimeAsFileTime@4 GetSystemTimePreciseAsFileTime@4 GetTempFileNameW@16 CreateFileW@28 WriteFile@20 CloseHandle@4 DeleteFileW@4 GetLastError@0 GetFileTime@16 CompareFileTime@8 SetFileTime@16 GetFileInformationByHandle@8 FileTimeToDosDateTime@12 DosDateTimeToFileTime@12 ExitProcess@4 >"$work/kernel32.def"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_filetime.c" -o "$work/filetime.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/filetime.obj" "$work/kernel32.lib"
