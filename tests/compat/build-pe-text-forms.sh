#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-text-forms.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
k=(ExitProcess@4 GetLastError@0 NormalizeString@20 IsNormalizedString@12 FoldStringW@20 LocalAlloc@8 LocalLock@4
    LocalUnlock@4 LocalSize@4 LocalFlags@4 LocalFree@4 GetProfileStringA@20 GetProfileStringW@20 GetDateFormatA@24
    GetTimeFormatA@24 VirtualLock@8 GetStringScripts@20 VerifyScripts@20 FindPackagesByPackageFamily@28 EnumCalendarInfoA@16
    QueueUserAPC2@16 SleepEx@8)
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
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        $([[ $1 == x86 ]] && echo -mrtd) -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_text_forms.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$4" \
        "$work"/{test.obj,kernel32.lib}
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
