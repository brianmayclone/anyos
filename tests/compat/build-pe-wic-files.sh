#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-wic-files.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 CreateFileW@28 WriteFile@20 SetFilePointerEx@20 CloseHandle@4 DeleteFileW@4 >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY WindowsCodecs.dll' EXPORTS WICCreateImagingFactory_Proxy@8 >"$tmp/wic.def"
printf '%s\n' 'LIBRARY ole32.dll' EXPORTS CreateStreamOnHGlobal@12 >"$tmp/ole.def"
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for dll in kernel wic ole; do llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror -fshort-wchar \
        -c "$(dirname "$0")/windows_wic_files.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$output" "$tmp/test.obj" "$tmp"/*.lib
done
