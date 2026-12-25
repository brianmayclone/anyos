#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-resource-library.sh OUT64 OUT32 TEXTS.dll CODE.dll
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
here=$(dirname "$0")
printf 'STRINGTABLE { 5 L"hello" }\n7 RCDATA { "abcd" }\n' >"$work/texts.rc"
llvm-rc /FO "$work/texts.res" "$work/texts.rc"
lld-link /machine:x86 /dll /noentry /out:"$3" "$work/texts.res"
echo 'int __stdcall start(void *a, int b, void *c) { return a || b || !c; }' >"$work/code.c"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -c "$work/code.c" -o "$work/code.obj"
lld-link /machine:x86 /dll /nodefaultlib /safeseh:no /base:0x12000000 /entry:start /out:"$4" "$work/code.obj" "$work/texts.res"
kernel32=(LoadLibraryW:4 FindResourceW:12 LoadResource:8 SizeofResource:8 FreeLibrary:4 ExitProcess:4)
user32=(LoadStringW:16)
build() {
    local triple=$1 machine=$2 link=$3 out=$4 dll item
    for dll in kernel32 user32; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$link" = x86 ]; then printf '%s@%s\n' "${item%:*}" "${item#*:}"; else printf '%s\n' "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$triple" -Os -ffreestanding -fshort-wchar -fno-stack-protector -Wall -Wextra -Werror \
        -c "$here/windows_resource_library.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console /out:"$out" \
        "$work/test.obj" "$work/kernel32.lib" "$work/user32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 "$1"
build i686-pc-windows-msvc i386 x86 "$2"
