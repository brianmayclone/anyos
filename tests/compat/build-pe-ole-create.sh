#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-ole-create.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
k=(ExitProcess@4 GetLastError@0 GetModuleHandleW@4 SetFileShortNameW@8)
o=(OleInitialize@4 OleUninitialize@0 CoRegisterClassObject@20 CoRevokeClassObject@4
    ReadClassStg@8 WriteClassStg@8 CreateItemMoniker@12 OleCreate@28 OleCreateLink@28
    OleCreateLinkEx@48 OleLoad@16 OleSave@12)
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
    library "$1" "$3" ole32 "${o[@]}"
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        $([[ $1 == x86 ]] && echo -mrtd) -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_ole_create.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$4" \
        "$work"/{test.obj,kernel32.lib,ole32.lib}
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
