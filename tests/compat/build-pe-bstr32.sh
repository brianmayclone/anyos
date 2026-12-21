#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS LoadLibraryA@4 GetProcAddress@8 ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY oleaut32.dll' EXPORTS 'SysAllocStringByteLen@8 @150 NONAME' SysStringLen@4 SysStringByteLen@4 SysFreeString@4 VariantCopy@8 >"$work/oleaut32.def"
# An optional second output exercises the same ordinal and binary BSTR on Win64.
build_probe() {
    local out=$1 target=$2 machine=$3 cpu=$4
    for dll in kernel32 oleaut32; do
        llvm-dlltool -m "$cpu" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_bstr32.c" -o "$work/oleaut32.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
        "$work/oleaut32.obj" "$work/kernel32.lib" "$work/oleaut32.lib"
}
build_probe "$1" i686 x86 i386
if [[ -n ${2:-} ]]; then
    sed -i -E 's/([[:alnum:]])@[0-9]+/\1/g' "$work"/*.def
    build_probe "$2" x86_64 x64 i386:x86-64
fi
