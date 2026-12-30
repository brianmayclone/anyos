#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-program-library.sh OUT32 OUT64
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
    library kernel32 ExitProcess@4 GetLastError@0 GetModuleFileNameW@12 GetModuleHandleW@4 CopyFileW@12 DeleteFileW@4 \
        LoadLibraryW@4 FreeLibrary@4 CreateFileW@28 CreateFileMappingW@24 MapViewOfFile@20 UnmapViewOfFile@4 CloseHandle@4
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_program_library.c" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /out:"$out" \
        "$tmp/test.obj" "$tmp"/kernel32.lib
}
build "$1" i686 x86 i386
build "$2" x86_64 x64 i386:x86-64
