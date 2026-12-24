#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-oleaut-ordinals.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
k=(ExitProcess@4 LoadLibraryA@4 GetProcAddress@8)
a=('SysAllocString@4 @2' 'SysFreeString@4 @6' 'SysStringLen@4 @7' 'SafeArrayDestroy@4 @16' 'SafeArrayGetElemsize@4 @18'
    'SafeArrayLock@4 @21' 'SafeArrayUnlock@4 @22' 'SafeArrayAccessData@8 @23' 'SafeArrayUnaccessData@4 @24'
    'SafeArrayGetVartype@8 @77' 'SystemTimeToVariantTime@8 @184' 'VariantTimeToSystemTime@12 @185' 'VarUI4FromStr@16 @277'
    'VarBstrCat@12 @313' 'VarBstrCmp@16 @314' 'SafeArrayCreateVector@12 @411')
build() { # machine target arch out
    local kernel=("${k[@]}") ole=("${a[@]}")
    if [[ $1 == x64 ]]; then
        kernel=("${k[@]%@*}")
        ole=("${a[@]/@+([0-9]) / }")
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${kernel[@]}" >"$work/kernel32.def"
    { printf '%s\n' 'LIBRARY oleaut32.dll' EXPORTS; printf '%s NONAME\n' "${ole[@]}"; } >"$work/oleaut32.def"
    for dll in kernel32 oleaut32; do
        llvm-dlltool -m "$3" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_oleaut_ordinals.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$4" \
        "$work"/{test.obj,kernel32.lib,oleaut32.lib}
}
shopt -s extglob
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
