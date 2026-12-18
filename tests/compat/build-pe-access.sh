#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetTempPathW@8 GetTempFileNameW@16 SetFileAttributesW@8 DeleteFileW@4 ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY api-ms-win-crt-filesystem-l1-1-0.dll' EXPORTS _access _waccess >"$work/fs.def"
printf '%s\n' 'LIBRARY ucrtbase.dll' EXPORTS _errno >"$work/crt.def"
for bits in 32 64; do
    target=i686 machine=i386
    if [[ $bits == 64 ]]; then
        target=x86_64 machine=i386:x86-64
        sed -i -E 's/@[0-9]+$//' "$work/kernel32.def"
    fi
    for lib in kernel32 fs crt; do
        llvm-dlltool -m "$machine" -k -d "$work/$lib.def" -l "$work/$lib.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_access.c" -o "$work/access.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1$bits.exe" \
        "$work/access.obj" "$work/kernel32.lib" "$work/fs.lib" "$work/crt.lib"
done
