#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-own-dbghelp.sh DIRECTORY32 DIRECTORY64
# Each directory gets own.exe and its dbghelp.dll.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
names='LoadLibraryW@4 LoadLibraryA@4 GetModuleHandleW@4 GetProcAddress@8 ExitProcess@4'
source="$(dirname "$0")/windows_own_dbghelp.c"
for bits in 32 64; do
    if [[ $bits == 32 ]]; then machine=i386 target=i686 link=x86 out=$1; else machine=i386:x86-64 target=x86_64 link=x64 out=$2; fi
    list=$names
    if [[ $bits == 64 ]]; then list=$(sed 's/@[0-9]*//g' <<<"$list"); fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS $list >"$tmp/kernel32.def"
    llvm-dlltool -m $machine -k -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
    mkdir -p "$out"
    compile=(clang --target=$target-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar
        -Wall -Wextra -Werror -c "$source")
    "${compile[@]}" -DLIBRARY -o "$tmp/library.obj"
    lld-link /machine:$link /safeseh:no /nodefaultlib /dll /entry:DllMain /export:OwnHelp /out:"$out/dbghelp.dll" /implib:"$tmp/own.lib" "$tmp/library.obj"
    "${compile[@]}" -o "$tmp/main.obj"
    lld-link /machine:$link /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out/own.exe" "$tmp/main.obj" "$tmp/kernel32.lib"
done
