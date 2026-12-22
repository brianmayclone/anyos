#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetTempPathA@8 GetTempFileNameA@16 \
    MultiByteToWideChar@24 DeleteFileA@4 GetLastError@0 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS GetFileSecurityA@20 GetFileSecurityW@20 \
    IsValidSecurityDescriptor@4 GetSecurityDescriptorLength@4 >"$work/advapi32.def"
for lib in kernel32 advapi32; do
    llvm-dlltool -m i386 -k -d "$work/$lib.def" -l "$work/$lib.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_filesecurity32.c" -o "$work/filesecurity.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
    "$work/filesecurity.obj" "$work/kernel32.lib" "$work/advapi32.lib"
