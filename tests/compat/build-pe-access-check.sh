#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-access-check.sh OUT32 OUT64, exit 0
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 GetLastError@0 GetTempPathW@8 GetTempFileNameW@16 \
    DeleteFileW@4 CloseHandle@4 VirtualAlloc@16 VirtualFree@12 >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY ADVAPI32.dll' EXPORTS OpenProcessToken@12 OpenThreadToken@16 ImpersonateSelf@4 RevertToSelf@0 \
    GetFileSecurityW@20 InitializeSecurityDescriptor@8 SetSecurityDescriptorDacl@16 \
    GetSecurityDescriptorDacl@16 InitializeAcl@12 AccessCheck@32 ConvertStringSecurityDescriptorToSecurityDescriptorW@16 >"$tmp/adv.def"
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for dll in kernel adv; do llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_access_check.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$output" "$tmp"/{test.obj,kernel.lib,adv.lib}
done
