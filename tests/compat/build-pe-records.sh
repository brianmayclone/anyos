#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-records.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 lstrcmpW@8 >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY msvcrt.dll' EXPORTS printf calloc free memset memcpy memcmp >"$tmp/crt.def"
printf '%s\n' 'LIBRARY ole32.dll' EXPORTS CoTaskMemAlloc@4 CoTaskMemFree@4 >"$tmp/ole.def"
printf '%s\n' 'LIBRARY oleaut32.dll' EXPORTS SafeArrayCreateEx@16 SafeArrayCreateVector@12 SafeArrayAllocDescriptorEx@12 \
    SafeArrayAllocData@4 SafeArrayGetVartype@8 SafeArrayGetRecordInfo@8 SafeArraySetRecordInfo@8 SafeArrayGetIID@8 \
    SafeArrayPutElement@12 SafeArrayGetElement@12 SafeArrayCopy@8 SafeArrayDestroy@4 VariantInit@4 VariantClear@4 \
    VariantCopy@8 VariantCopyInd@8 SysAllocString@4 SysFreeString@4 GetRecordInfoFromTypeInfo@8 \
    GetRecordInfoFromGuids@24 LoadRegTypeLib@20 >"$tmp/automation.def"
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for dll in kernel crt ole automation; do llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_records.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$output" "$tmp/test.obj" "$tmp"/{kernel,crt,ole,automation}.lib
done
