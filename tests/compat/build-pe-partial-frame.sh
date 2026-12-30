#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-partial-frame.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
build() { # OUT TARGET MACHINE LIBRARIES
    library() {
        local names=("${@:2}")
        [[ $machine == x64 ]] && names=("${names[@]%@*}")
        printf '%s\n' "LIBRARY $1.dll" EXPORTS "${names[@]}" >"$tmp/$1.def"
        llvm-dlltool -k -m "$libraries" -d "$tmp/$1.def" -l "$tmp/$1.lib"
    }
    local out=$1 target=$2 machine=$3 libraries=$4
    library kernel32 ExitProcess@4 CreateThread@24 WaitForSingleObject@8
    library user32 DefWindowProcW@16 RegisterClassW@4 CreateWindowExW@48 DestroyWindow@4 GetDC@4 ReleaseDC@8 FillRect@12 \
        PeekMessageW@20 DispatchMessageW@4
    library gdi32 StretchDIBits@52 GetStockObject@4 GetPixel@12 CreateCompatibleDC@4 CreateDIBSection@24 \
        SelectObject@8 BitBlt@36
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding \
        -fno-stack-protector -Wall -Wextra -Werror -c "$(dirname "$0")/windows_partial_frame.c" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:windows /entry:start /out:"$out" \
        "$tmp/test.obj" "$tmp"/{kernel32,user32,gdi32}.lib
}
build "$1" i686 x86 i386
build "$2" x86_64 x64 i386:x86-64
