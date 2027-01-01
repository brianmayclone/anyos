#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess GetModuleHandleA LoadLibraryA \
    GetProcAddress GetLastError SetLastError VirtualFree FlushFileBuffers CreateFileW CloseHandle DeleteFileW \
    GetFinalPathNameByHandleW WriteFile GetFileInformationByHandleEx >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_amd_icd_imports.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$out" "$work/client.obj" "$work/kernel32.lib"
