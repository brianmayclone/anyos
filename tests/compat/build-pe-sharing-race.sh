#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-sharing-race.sh PE32.exe PE32+.exe
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 CreateFileW@28 CloseHandle@4 DeleteFileW@4 GetLastError@0 \
    GetTickCount@0 CreateThread@24 WaitForSingleObject@8 >"$tmp/kernel32.def"
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp/kernel32.def"
    fi
    llvm-dlltool -m "$arch" -k -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_sharing_race.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$output" "$tmp/test.obj" "$tmp/kernel32.lib"
done
