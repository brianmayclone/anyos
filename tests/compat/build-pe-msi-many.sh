#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-msi-many.sh PE32.exe PE64.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local arch=$1 target=$2 machine=$3 out=$4 names=(MsiQueryProductStateW@4 MsiGetProductInfoW@16) exit=ExitProcess@4
    if [[ $arch == x64 ]]; then names=("${names[@]%@*}"); exit=ExitProcess; fi
    printf '%s\n' 'LIBRARY msi.dll' EXPORTS "${names[@]}" >"$work/msi.def"
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "$exit" >"$work/kernel32.def"
    for dll in msi kernel32; do llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_msi_many.c" -o "$work/test.obj"
    lld-link /machine:"$arch" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work"/*.obj "$work"/*.lib
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
