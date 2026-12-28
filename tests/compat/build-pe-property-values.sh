#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-property-values.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() { # machine arch dll names...
    local machine=$1 arch=$2 dll=$3
    shift 3
    local list=("$@")
    [[ $machine == x64 ]] && list=("${list[@]%@*}")
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
    llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
build() { # machine target arch out
    library "$1" "$3" kernel32 ExitProcess@4 LoadLibraryA@4 GetProcAddress@8
    library "$1" "$3" ole32 PropVariantClear@4
    library "$1" "$3" oleaut32 SysFreeString@4 SysStringLen@4
    library "$1" "$3" propsys InitPropVariantFromBuffer@12 InitPropVariantFromFileTime@8 \
        InitPropVariantFromStringVector@12 PropVariantToBSTR@8 PropVariantCompareEx@16 PSCreateMemoryPropertyStore@8
    library "$1" "$3" mpr WNetGetUserW@12 WNetGetUniversalNameW@16 WNetGetLastErrorW@20
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        $([[ $1 == x86 ]] && echo -mrtd) -fshort-wchar -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_property_values.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$4" \
        "$work"/{test.obj,kernel32.lib,ole32.lib,oleaut32.lib,propsys.lib,mpr.lib}
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
