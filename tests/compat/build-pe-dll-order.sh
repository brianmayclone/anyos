#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-dll-order.sh DIR: DIR/{32,64}/{program,system}
set -euo pipefail
source=$(cd "$(dirname "$0")" && pwd)/windows_dll_order.c
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4 names place dir name
    names=(GetCurrentProcessId@0 LoadLibraryW@4 LoadLibraryExW@12 GetProcAddress@8 FreeLibrary@4 ExitProcess@4)
    if [[ $machine == x64 ]]; then names=("${names[@]%@*}"); fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${names[@]}" >"$work/kernel32.def"
    llvm-dlltool -m "$arch" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    local compile=(clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fshort-wchar -fno-stack-protector -Wall -Wextra -Werror -c "$source")
    for place in 1 2; do
        dir=$out/$([[ $place == 1 ]] && echo system || echo program)
        mkdir -p "$dir"
        "${compile[@]}" -DPLACE=$place -o "$work/dll.obj"
        for name in order late third only; do
            if [[ $place$name == 2only ]]; then continue; fi
            lld-link /machine:"$machine" /dll /nodefaultlib /entry:DllMain /out:"$dir/wxe-$name.dll" \
                /implib:"$work/wxe-$name.lib" "$work/dll.obj" "$work/kernel32.lib"
        done
    done
    "${compile[@]}" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out/program/dll-order.exe" "$work/test.obj" "$work/kernel32.lib" "$work/wxe-order.lib"
}
build x86 i686 i386 "$1/32"
build x64 x86_64 i386:x86-64 "$1/64"

# Optional negative fixture. The same PE32 program must be rejected before
# entry with a diagnostic naming "wxe-order.dll" and its PE32+ DLL format.
if [[ ${2:-} == --wrong-machine ]]; then
    mkdir -p "$1/wrong-machine"
    cp "$1/32/program/dll-order.exe" "$1/wrong-machine/"
    cp "$1/64/program/wxe-order.dll" "$1/wrong-machine/"
fi
