#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-nt-open-options.sh OUT32 OUT64
set -euo pipefail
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
    library kernel32 ExitProcess@4 CloseHandle@4 RemoveDirectoryW@4 DeleteFileW@4 GetFileAttributesW@4
    library ntdll NtCreateFile@44 NtOpenFile@24
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_nt_open_options.c" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /out:"$out" \
        "$tmp/test.obj" "$tmp/kernel32.lib" "$tmp/ntdll.lib"
}
build "$1" i686 x86 i386
build "$2" x86_64 x64 i386:x86-64
