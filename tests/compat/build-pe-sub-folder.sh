#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-sub-folder.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4
    library() {
        local dll=$1 names=("${@:2}")
        if [[ $machine == x64 ]]; then names=("${names[@]%@*}"); fi
        printf '%s\n' "LIBRARY $dll" EXPORTS "${names[@]}" >"$tmp/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    }
    library kernel32.dll ExitProcess@4 GetFileAttributesW@4 RemoveDirectoryW@4
    library shell32.dll SHGetFolderPathW@20 SHGetFolderPathAndSubDirW@24 SHGetFolderPathAndSubDirA@24
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_sub_folder.c" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /safeseh:no /out:"$out" \
        "$tmp/test.obj" "$tmp/kernel32.dll.lib" "$tmp/shell32.dll.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
