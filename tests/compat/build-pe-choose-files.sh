#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-choose-files.sh PE32.exe PE32+.exe
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
declare -A names=(
    [kernel32]='GetModuleHandleW@4 ExitProcess@4 CreateDirectoryW@8 RemoveDirectoryW@4 DeleteFileW@4 CreateFileW@28 CloseHandle@4'
    [user32]='CreateWindowExW@48 DestroyWindow@4 SendMessageW@16'
    [comdlg32]='GetOpenFileNameW@4 CommDlgExtendedError@0'
    [shell32]='SHBrowseForFolderW@4 SHBrowseForFolderA@4 SHGetPathFromIDListW@8 ILFree@4'
)
for bits in 32 64; do
    if [[ $bits == 32 ]]; then machine=i386 target=i686 link=x86 out=$1; else machine=i386:x86-64 target=x86_64 link=x64 out=$2; fi
    for dll in "${!names[@]}"; do
        list=${names[$dll]}
        if [[ $bits == 64 ]]; then list=$(sed 's/@[0-9]*//g' <<<"$list"); fi
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list >"$tmp/$dll.def"
        llvm-dlltool -m $machine -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    done
    clang --target=$target-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar -mno-stack-arg-probe \
        -Wall -Wextra -Wno-missing-field-initializers -Wno-missing-braces -Wno-int-conversion -Werror -c "$(dirname "$0")/windows_choose_files.c" -o "$tmp/main.obj"
    lld-link /machine:$link /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:windows /out:"$out" "$tmp/main.obj" "$tmp"/*.lib
done
