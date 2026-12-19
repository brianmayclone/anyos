#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4
    local names=(CreateFileW@28 WriteFile@20 CloseHandle@4 DeleteFileW@4 ExitProcess@4 LoadLibraryA@4 GetProcAddress@8)
    if [[ $machine == x64 ]]; then names=("${names[@]%@*}"); fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${names[@]}" >"$work/kernel32.def"
    llvm-dlltool -m "$arch" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    local related=MsiEnumRelatedProductsW patch=MsiGetPatchInfoW
    if [[ $machine == x86 ]]; then related+=@16; patch+=@16; fi
    printf '%s\n' 'LIBRARY msi.dll' EXPORTS "$patch @179 NONAME" "$related @205 NONAME" >"$work/msi.def"
    llvm-dlltool -m "$arch" -k -d "$work/msi.def" -l "$work/msi.lib"
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -DWXE_MSI_STANDALONE -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_msi.c" -o "$work/msi.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out" "$work/msi.obj" "$work/kernel32.lib" "$work/msi.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
