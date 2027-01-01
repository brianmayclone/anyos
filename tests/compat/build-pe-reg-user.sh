#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-reg-user.sh reguser32.exe reguser64.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4 dll
    local kernel=(ExitProcess@4)
    local registry=(RegCreateKeyExW@36 RegSetValueExW@24 RegCloseKey@4 RegDeleteKeyW@8)
    local shell=(SHRegGetUSValueW@32 SHRegGetUSValueA@32)
    if [[ $machine == x64 ]]; then
        kernel=("${kernel[@]%@*}")
        registry=("${registry[@]%@*}")
        shell=("${shell[@]%@*}")
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${kernel[@]}" >"$work/kernel32.def"
    printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS "${registry[@]}" >"$work/advapi32.def"
    printf '%s\n' 'LIBRARY shlwapi.dll' EXPORTS "${shell[@]}" >"$work/shlwapi.def"
    for dll in kernel32 advapi32 shlwapi; do
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_reg_user.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work/kernel32.lib" "$work/advapi32.lib" "$work/shlwapi.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
