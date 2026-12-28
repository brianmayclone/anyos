#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-gdi-many.sh OUTDIR [BITS...] (gm64.exe; 32 bits have only 32 contexts so far)
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
out=$1
shift
for bits in "${@:-64}"; do
    if [[ $bits == 32 ]]; then target=i686 machine=x86 arch=i386; else target=x86_64 machine=x64 arch=i386:x86-64; fi
    library() { # name exports...
        local names=("${@:2}")
        if [[ $bits == 64 ]]; then names=("${names[@]%@*}"); fi
        printf '%s\n' "LIBRARY $1.dll" EXPORTS "${names[@]}" >"$work/$1.def"
        llvm-dlltool -m "$arch" -k -d "$work/$1.def" -l "$work/$1.lib"
    }
    library kernel32 ExitProcess@4
    library user32 GetDC@4 ReleaseDC@8
    library gdi32 CreateCompatibleDC@4 DeleteDC@4 CreateBitmap@20 SelectObject@8 DeleteObject@4 SetPixel@16 GetPixel@12
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_gdi_many.c" -o "$work/test.obj"
    lld-link "/machine:$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no \
        "/out:$out/gm$bits.exe" "$work/test.obj" "$work"/{kernel32,user32,gdi32}.lib
done
