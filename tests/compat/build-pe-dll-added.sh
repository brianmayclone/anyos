#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-dll-added.sh OUT32 OUT64
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
here=$(dirname "$0")
printf 'STRINGTABLE { 5 L"hello" }\n' >"$work/texts.rc"
llvm-rc /FO "$work/texts.res" "$work/texts.rc"
kernel32=(CreateFileW:28 WriteFile:20 CloseHandle:4 DeleteFileW:4 CreateDirectoryW:8 RemoveDirectoryW:4 GetLastError:0
    LoadLibraryExW:12 AddDllDirectory:4 RemoveDllDirectory:4 FreeLibrary:4 ExitProcess:4)
build() { # target, machine of the import library, of the linker, prefix of names, output
    local dll item
    for dll in kernel32; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$3" = x86 ]; then printf '%s@%s\n' "${item%:*}" "${item#*:}"; else printf '%s\n' "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -m "$2" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    lld-link /machine:"$3" /dll /noentry /dynamicbase /base:0x10000000 /out:"$work/texts.dll" "$work/texts.res"
    printf '.section .rdata,"dr"\n.globl %stexts\n%stexts: .incbin "%s"\n.globl %stexts_end\n%stexts_end:\n' \
        "$4" "$4" "$work/texts.dll" "$4" "$4" >"$work/texts.s"
    clang --target="$1" -c "$work/texts.s" -o "$work/texts.obj"
    clang --target="$1" -Os -ffreestanding -fshort-wchar -fno-stack-protector -Wall -Wextra -Werror \
        -c "$here/windows_dll_added.c" -o "$work/test.obj"
    lld-link /machine:"$3" /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console /out:"$5" \
        "$work/test.obj" "$work/texts.obj" "$work/kernel32.lib"
}
build i686-pc-windows-msvc i386 x86 _ "$1"
build x86_64-pc-windows-msvc i386:x86-64 x64 "" "$2"
