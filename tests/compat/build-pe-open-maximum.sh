#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-open-maximum.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 GetLastError@0 GetCurrentProcessId@0 OpenProcess@12 CloseHandle@4 \
    ReadProcessMemory@20 GetExitCodeProcess@8 LocalFree@4 >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY ADVAPI32.dll' EXPORTS OpenProcessToken@12 GetTokenInformation@20 EqualSid@8 SetEntriesInAclA@16 GetAce@12 >"$tmp/advapi.def"
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for dll in kernel advapi; do llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_open_maximum.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$output" "$tmp/test.obj" "$tmp/kernel.lib" "$tmp/advapi.lib"
done
