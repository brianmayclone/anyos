#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-no-printer.sh PE32.exe PE32+.exe
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
declare -A names=(
    [kernel32]='ExitProcess@4 GetLastError@0 SetLastError@4'
    [user32]='GetDC@4 ReleaseDC@8 mouse_event@20'
    [gdi32]='StartDocW@8 StartDocA@8'
    [comdlg32]='PrintDlgW@4 PrintDlgA@4 PageSetupDlgW@4 PrintDlgExW@4'
    [mpr]='WNetOpenEnumW@20 WNetCloseEnum@4 WNetAddConnection2W@16 WNetCancelConnection2W@12'
    [sensapi]='IsNetworkAlive@4 IsDestinationReachableW@8'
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
        -Wall -Wextra -Wno-missing-field-initializers -Wno-missing-braces -Wno-int-conversion -Werror -c "$(dirname "$0")/windows_no_printer.c" -o "$tmp/main.obj"
    lld-link /machine:$link /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:windows /out:"$out" "$tmp/main.obj" "$tmp"/*.lib
done
