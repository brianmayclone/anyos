#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-indirect-string.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf 'STRINGTABLE { 7 L"Stra\\x00dfe" }\n' >"$tmp/test.rc"
llvm-rc /fo "$tmp/test.res" "$tmp/test.rc"
build() {
    local machine=$1 target=$2 arch=$3 out=$4
    library() {
        local dll=$1 names=("${@:2}")
        if [[ $machine == x64 ]]; then names=("${names[@]%@*}"); fi
        printf '%s\n' "LIBRARY $dll" EXPORTS "${names[@]}" >"$tmp/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    }
    library kernel32.dll ExitProcess@4 GetModuleFileNameW@12 lstrcmpW@8
    library shlwapi.dll SHLoadIndirectString@16
    library advapi32.dll RegCreateKeyExW@36 RegSetValueExW@24 RegDeleteKeyW@8 RegCloseKey@4 RegLoadMUIStringW@28
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_indirect_string.c" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /safeseh:no /out:"$out" \
        "$tmp/test.obj" "$tmp/test.res" "$tmp"/{kernel32,shlwapi,advapi32}.dll.lib
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
