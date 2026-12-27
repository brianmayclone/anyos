#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-create-attributes.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
system='ExitProcess@4 CreateFileW@28 CreateFileA@28 WriteFile@20 GetFileSize@8 CloseHandle@4 GetFileAttributesW@4 SetFileAttributesW@8 DeleteFileW@4 GetLastError@0'
for arch in x86 x64; do
    if [[ $arch == x86 ]]; then target=i686 machine=i386 out=$1 names=$system
    else target=x86_64 machine=i386:x86-64 out=$2 names=$(sed 's/@[0-9]*//g' <<<"$system"); fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS $names >"$work/kernel32.def"
    llvm-dlltool -m "$machine" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$target"-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar -Dwchar_t=__WCHAR_TYPE__ -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_create_attributes.c" -o "$work/test.obj"
    lld-link /machine:"$arch" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" "$work"/*.lib
done
