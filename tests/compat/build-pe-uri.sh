#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-uri.sh PE32.exe PE32+.exe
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
    library "$1" "$3" kernel32 ExitProcess@4
    library "$1" "$3" oleaut32 SysFreeString@4
    library "$1" "$3" urlmon CreateUri@16 CreateUriWithFragment@20 IsValidURL@12
    library "$1" "$3" uiautomationcore UiaLookupId@8
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        $([[ $1 == x86 ]] && echo -mrtd) -fshort-wchar -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_uri.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$4" \
        "$work"/{test.obj,kernel32.lib,oleaut32.lib,urlmon.lib,uiautomationcore.lib}
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
