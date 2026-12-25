#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-ini-unicode.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # machine target arch out
    local libs=()
    while read -r dll names; do
        [[ $1 == x64 ]] && names=$(sed 's/@[0-9]*//g' <<<"$names")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $names >"$work/$dll.def"
        llvm-dlltool -m "$3" -k -d "$work/$dll.def" -l "$work/$dll.lib"
        libs+=("$work/$dll.lib")
    done <<'L'
kernel32 ExitProcess@4 GetTempPathW@8 GetTempFileNameW@16 CreateFileW@28 WriteFile@20 ReadFile@20 CloseHandle@4 DeleteFileW@4 WideCharToMultiByte@32 GetPrivateProfileStringW@24 GetPrivateProfileStringA@24 GetPrivateProfileIntW@16 GetPrivateProfileIntA@16 GetPrivateProfileSectionNamesW@12 GetPrivateProfileSectionW@16 WritePrivateProfileStringW@16 WritePrivateProfileStringA@16
L
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_ini_unicode.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$4" \
        "$work/test.obj" "${libs[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
