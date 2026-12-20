#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS VirtualQuery@12 CreateFileMappingW@24 MapViewOfFile@20 UnmapViewOfFile@4 \
    GetHandleInformation@8 GetLastError@0 DuplicateHandle@28 CloseHandle@4 ExitProcess@4 >"$tmp/x86.def"
sed -E 's/@[0-9]+$//' "$tmp/x86.def" >"$tmp/x64.def"
for mode in x86 x64; do
    if [[ $mode == x86 ]]; then target=i686; machine=i386; else target=x86_64; machine=i386:x86-64; fi
    llvm-dlltool -m "$machine" -k -d "$tmp/$mode.def" -l "$tmp/kernel32.lib"
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_section_rights.c" -o "$tmp/rights.obj"
    lld-link /machine:"$mode" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1/$mode.exe" \
        "$tmp/rights.obj" "$tmp/kernel32.lib"
done
