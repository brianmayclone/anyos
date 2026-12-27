#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-multimedia.sh DIR: multimedia32.exe and multimedia64.exe
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetLastError@0 GetCurrentThread@0 GetThreadPriority@4 >"$tmp/kernel32.def"
printf '%s\n' 'LIBRARY avrt.dll' EXPORTS AvSetMmThreadCharacteristicsA@8 AvSetMmThreadCharacteristicsW@8 \
    AvSetMmThreadPriority@8 AvRevertMmThreadCharacteristics@4 >"$tmp/avrt.def"
printf '%s\n' 'LIBRARY avicap32.dll' EXPORTS capCreateCaptureWindowA@32 capGetDriverDescriptionA@20 >"$tmp/avicap32.def"
for bits in 32 64; do
    if [[ $bits == 32 ]]; then machine=i386 target=i686 link=x86 strip=; else machine=i386:x86-64 target=x86_64 link=x64 strip='s/@[0-9]+$//'; fi
    for dll in kernel32 avrt avicap32; do
        sed -E "$strip" "$tmp/$dll.def" >"$tmp/now.def"
        llvm-dlltool -m "$machine" -k -d "$tmp/now.def" -l "$tmp/$dll.lib"
    done
    clang --target=$target-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$here/windows_multimedia.c" -o "$tmp/probe.obj"
    lld-link /machine:$link /nodefaultlib /entry:mainCRTStartup /subsystem:console "/out:$1/multimedia$bits.exe" \
        "$tmp/probe.obj" "$tmp"/{kernel32,avrt,avicap32}.lib
done
