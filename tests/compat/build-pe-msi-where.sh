#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-msi-where.sh OUT32 OUT64
set -euo pipefail
source=$(dirname "$0")/windows_msi_where.c
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
build() { # OUT TARGET MACHINE LIBRARIES
    library() {
        local names=("${@:2}")
        [[ $machine == x64 ]] && names=("${names[@]%@*}")
        printf '%s\n' "LIBRARY $1.dll" EXPORTS "${names[@]}" >"$tmp/$1.def"
        llvm-dlltool -k -m "$libraries" -d "$tmp/$1.def" -l "$tmp/$1.lib"
    }
    local out=$1 target=$2 machine=$3 libraries=$4
    library kernel32 ExitProcess@4
    library msi MsiOpenDatabaseW@12 MsiDatabaseOpenViewW@12 MsiViewExecute@8 MsiViewFetch@8 MsiCreateRecord@4 \
        MsiRecordSetStringW@12 MsiRecordSetInteger@12 MsiRecordGetInteger@8 MsiRecordIsNull@8 MsiCloseHandle@4
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$source" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /out:"$out" "$tmp"/{test.obj,kernel32.lib,msi.lib}
}
build "$1" i686 x86 i386
build "$2" x86_64 x64 i386:x86-64
