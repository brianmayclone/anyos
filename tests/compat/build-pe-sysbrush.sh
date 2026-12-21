#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY user32.dll' EXPORTS GetSysColorBrush@4 GetSysColor@4 GetDC@4 ReleaseDC@8 >"$tmp/user32.def"
printf '%s\n' 'LIBRARY shlwapi.dll' EXPORTS ColorRGBToHLS@16 ColorHLSToRGB@12 >"$tmp/shlwapi.def"
printf '%s\n' 'LIBRARY gdi32.dll' EXPORTS SelectObject@8 GetObjectW@12 DeleteObject@4 >"$tmp/gdi32.def"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 >"$tmp/kernel32.def"
for arch in 32 64; do
    target=i686; machine=x86; cpu=i386
    if [[ $arch == 64 ]]; then
        target=x86_64; machine=x64; cpu=i386:x86-64
        sed -i 's/@[0-9]*$//' "$tmp"/*.def
    fi
    for dll in user32 gdi32 shlwapi kernel32; do
        llvm-dlltool -m "$cpu" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_sysbrush.c" -o "$tmp/sysbrush.obj"
    lld-link /machine:$machine /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$1$arch.exe" "$tmp/sysbrush.obj" "$tmp"/*.lib
done
