#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-ole-data.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
k=(ExitProcess@4)
u=(RegisterClipboardFormatW@4 CreateAcceleratorTableW@8 DestroyAcceleratorTable@4)
o=(OleInitialize@4 OleUninitialize@0 CoRegisterClassObject@20 CoRevokeClassObject@4 CreateStreamOnHGlobal@12
    OleQueryCreateFromData@4 OleQueryLinkFromData@4 OleCreateFromData@28 OleCreateLinkFromData@28
    OleCreateFromFile@32 OleCreateLinkToFile@28 GetClassFile@8 CoGetObject@16 BindMoniker@16 IsAccelerator@16
    OleTranslateAccelerator@12 CoFileTimeNow@4 CoIsOle1Class@4 CoMarshalHresult@8 CoUnmarshalHresult@8
    OleCreateDefaultHandler@16 OleSetMenuDescriptor@20)
library() { # machine arch dll names...
    local machine=$1 arch=$2 dll=$3
    shift 3
    local list=("$@")
    [[ $machine == x64 ]] && list=("${list[@]%@*}")
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
    llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
build() { # machine target arch out
    library "$1" "$3" kernel32 "${k[@]}"
    library "$1" "$3" user32 "${u[@]}"
    library "$1" "$3" ole32 "${o[@]}"
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        $([[ $1 == x86 ]] && echo -mrtd) -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_ole_data.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$4" \
        "$work"/{test.obj,kernel32.lib,user32.lib,ole32.lib}
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
