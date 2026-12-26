#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-file-icon.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4 dll
    declare -A names=(
        [kernel32]="ExitProcess@4"
        [user32]="GetIconInfo@8 DestroyIcon@4 GetSystemMetrics@4"
        [gdi32]="GetObjectW@12 DeleteObject@4"
        [comctl32]="ImageList_GetImageCount@4 ImageList_GetIconSize@12"
        [advapi32]="RegCreateKeyExW@36 RegSetValueExW@24 RegCloseKey@4 RegDeleteTreeW@8"
        [shell32]="SHGetFileInfoW@20"
    )
    local libs=()
    for dll in "${!names[@]}"; do
        local list=(${names[$dll]})
        [[ $machine == x64 ]] && list=("${list[@]%@*}")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
        libs+=("$work/$dll.lib")
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_file_icon.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "${libs[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
