#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-caches.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names="ExitProcess@4 GetLastError@0 GetLogicalProcessorInformation@8 GetLogicalProcessorInformationEx@12"
build() { # link target machine out
    local list=$names
    [[ $1 == x64 ]] && list=$(sed 's/@[0-9]*//g' <<<"$names")
    printf '%s\n' "LIBRARY kernel32.dll" EXPORTS $list >"$work/k.def"
    llvm-dlltool -m "$3" -k -d "$work/k.def" -l "$work/k.lib"
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_caches.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$4" "$work/test.obj" "$work/k.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
