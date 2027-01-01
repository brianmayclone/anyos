#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-file-inherit.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 GetTempPathW@8 GetCurrentProcessId@0 \
    CreateDirectoryW@8 RemoveDirectoryW@4 CreateFileW@28 CloseHandle@4 DeleteFileW@4 LocalFree@4 >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY ADVAPI32.dll' EXPORTS GetNamedSecurityInfoW@32 SetNamedSecurityInfoW@28 \
    GetSecurityDescriptorLength@4 IsValidAcl@4 >"$tmp/advapi.def"
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for dll in kernel advapi; do llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_file_inherit.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$output" \
        "$tmp/test.obj" "$tmp/kernel.lib" "$tmp/advapi.lib"
done
