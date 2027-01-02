#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-combo-enter.sh [OUT32] OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
build() {
    local target=$1 machine=$2 out=$3 dll names
    while read -r dll names; do
        if [[ $target == x86_64 ]]; then
            names=$(sed -E 's/@[0-9]+//g' <<<"$names")
        fi
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $names >"$tmp/$dll.def"
        llvm-dlltool -m "$machine" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    done <<'IMPORTS'
kernel32 GetModuleHandleW@4 ExitProcess@4 OutputDebugStringA@4
user32 DialogBoxIndirectParamW@20 EndDialog@8 GetDlgItem@8 SetFocus@4 GetFocus@0 SendMessageW@16 SetTimer@16
IMPORTS
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_combo_enter.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$out" \
        "$tmp/test.obj" "$tmp/kernel32.lib" "$tmp/user32.lib"
}
if [[ $# == 2 ]]; then
    build i686 i386 "$1"
    shift
fi
build x86_64 i386:x86-64 "$1"
