#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-file-lists.sh OUT32 OUT64 [APPROVED32]
# The first two need root. The third asks for an administrator if its name contains "setup".
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 GetLastError@0 CreateDirectoryW@8 RemoveDirectoryW@4 \
 LocalFree@4 >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY ADVAPI32.dll' EXPORTS ConvertStringSecurityDescriptorToSecurityDescriptorW@16 \
    GetSecurityDescriptorDacl@16 GetSecurityDescriptorLength@4 GetNamedSecurityInfoW@32 SetNamedSecurityInfoW@28 \
    >"$tmp/advapi.def"
build() { # target output flags
    clang --target="$1-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror ${3:-} \
        -c "$(dirname "$0")/windows_file_lists.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$2" "$tmp/test.obj" "$tmp/kernel.lib" "$tmp/advapi.lib"
}
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for dll in kernel advapi; do llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    build "$target" "$output"
    [[ $target != i686 || -z ${3:-} ]] || build "$target" "$3" -DAPPROVED
done
