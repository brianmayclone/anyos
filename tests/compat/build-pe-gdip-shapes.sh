#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-gdip-shapes.sh [OUT64 [OUT32]]
set -euo pipefail
source=$(dirname "$0")/windows_gdip_shapes.c
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local triple=$1 machine=$2 link=$3 out=$4 name arguments count
    printf 'LIBRARY kernel32.dll\nEXPORTS\nExitProcess%s\n' "$([ "$link" = x86 ] && echo @4)" >"$work/kernel32.def"
    printf 'LIBRARY gdiplus.dll\nEXPORTS\n' >"$work/gdiplus.def"
    while IFS='(' read -r name arguments; do
        count=$(($(tr -cd , <<<"$arguments" | wc -c) + 1))
        if [ "$link" = x86 ]; then echo "$name@$((4 * count))"; else echo "$name"; fi
    done < <(sed -n 's/^API \(.*\));$/\1/p' "$source") >>"$work/gdiplus.def"
    for name in kernel32 gdiplus; do llvm-dlltool -m "$machine" -k -d "$work/$name.def" -l "$work/$name.lib"; done
    clang --target="$triple" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin -Wall -Wextra -Werror \
        -c "$source" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/gdiplus.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 "${1:-gdipshapes64.exe}"
build i686-pc-windows-msvc i386 x86 "${2:-gdipshapes32.exe}"
