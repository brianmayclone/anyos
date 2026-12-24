#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-resource-names.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat >"$work/test.rc" <<'R'
LANGUAGE 9, 1
First.7z PACK { 1 }
Second PACK { 2 }
42 PACK { 3 }
7 RCDATA { 4 }
LANGUAGE 7, 1
42 PACK { 5 }
R
llvm-rc /fo "$work/test.res" "$work/test.rc"
build() { # machine target arch out
    local libs=()
    while read -r dll names; do
        [[ $1 == x64 ]] && names=$(sed 's/@[0-9]*//g' <<<"$names")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $names >"$work/$dll.def"
        llvm-dlltool -m "$3" -k -d "$work/$dll.def" -l "$work/$dll.lib"
        libs+=("$work/$dll.lib")
    done <<'L'
kernel32 ExitProcess@4 GetLastError@0 EnumResourceTypesW@12 EnumResourceTypesA@12 EnumResourceNamesW@16 EnumResourceNamesA@16 EnumResourceNamesExW@24 EnumResourceLanguagesW@20 LoadLibraryExW@12 FreeLibrary@4 GetModuleFileNameW@12 FindResourceW@12 SizeofResource@8 LoadResource@8
wer WerReportCreate@16 WerReportSetParameter@16 WerReportSubmit@16 WerReportCloseHandle@4
L
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_resource_names.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$4" \
        "$work/test.obj" "$work/test.res" "${libs[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
