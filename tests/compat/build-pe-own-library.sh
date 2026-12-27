#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-own-library.sh DIR: DIR/own32 and DIR/own64, each with own.exe and its libraries
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryA@4 GetProcAddress@8 >"$tmp/kernel32.def"
printf '%s\n' 'LIBRARY avrt.dll' EXPORTS AvRevertMmThreadCharacteristics@4 >"$tmp/avrt.def"
printf '%s\n' 'LIBRARY d3dcompiler_47.dll' EXPORTS D3DCreateBlob@8 >"$tmp/d3dcompiler_47.def"
for bits in 32 64; do
    if [[ $bits == 32 ]]; then machine=i386 target=i686 link=x86 strip=; else machine=i386:x86-64 target=x86_64 link=x64 strip='s/@[0-9]+$//'; fi
    out=$1/own$bits
    mkdir -p "$out"
    for dll in kernel32 avrt d3dcompiler_47; do
        sed -E "$strip" "$tmp/$dll.def" >"$tmp/now.def"
        llvm-dlltool -m "$machine" -k -d "$tmp/now.def" -l "$tmp/$dll.lib"
    done
    compile=(clang "--target=$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror
        -c "$here/windows_own_library.c")
    "${compile[@]}" -o "$tmp/own.obj"
    "${compile[@]}" -DLIBRARY -o "$tmp/library.obj"
    printf '%s\n' EXPORTS AvRevertMmThreadCharacteristics D3DCreateBlob >"$tmp/library.def"
    for dll in avrt d3dcompiler_47; do
        lld-link /machine:$link /nodefaultlib /dll /entry:DllMain "/def:$tmp/library.def" "/out:$out/$dll.dll" \
            "/implib:$tmp/unused.lib" "$tmp/library.obj"
    done
    lld-link /machine:$link /nodefaultlib /entry:mainCRTStartup /subsystem:console "/out:$out/own.exe" \
        "$tmp/own.obj" "$tmp"/{kernel32,avrt,d3dcompiler_47}.lib
done
