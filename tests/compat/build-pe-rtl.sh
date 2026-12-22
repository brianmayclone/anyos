#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4
    local kernel=(ExitProcess@4)
    local nt=(RtlInitUnicodeString@8 RtlCopyUnicodeString@8 RtlFreeUnicodeString@4 RtlCompareUnicodeString@12
        RtlEqualUnicodeString@12 RtlPrefixUnicodeString@12 RtlIntegerToUnicodeString@12 RtlIsNameInExpression@16
        RtlGetCurrentPeb@0 RtlDosPathNameToNtPathName_U@16 RtlInitializeGenericTableAvl@20
        RtlInsertElementGenericTableAvl@16 RtlLookupElementGenericTableAvl@8 RtlDeleteElementGenericTableAvl@8
        RtlEnumerateGenericTableAvl@8 RtlEnumerateGenericTableWithoutSplayingAvl@8 RtlIsGenericTableEmptyAvl@4)
    if [[ $machine == x64 ]]; then
        kernel=("${kernel[@]%@*}")
        nt=("${nt[@]%@*}")
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${kernel[@]}" >"$work/kernel32.def"
    printf '%s\n' 'LIBRARY ntdll.dll' EXPORTS "${nt[@]}" >"$work/ntdll.def"
    for dll in kernel32 ntdll; do
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_rtl.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out" "$work/test.obj" "$work/kernel32.lib" "$work/ntdll.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
