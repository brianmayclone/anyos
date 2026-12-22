#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4
    local kernel=(ExitProcess@4 GetLastError@0 GetACP@0 SearchPathW@24 SearchPathA@24 GetVolumePathNameW@12
        QueryDosDeviceW@12 K32GetMappedFileNameW@16 GetModuleFileNameW@12)
    if [[ $machine == x64 ]]; then
        kernel=("${kernel[@]%@*}")
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${kernel[@]}" >"$work/kernel32.def"
    llvm-dlltool -m "$arch" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_search_path.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out" "$work/test.obj" "$work/kernel32.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
