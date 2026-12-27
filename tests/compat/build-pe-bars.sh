#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-bars.sh PE32.exe PE32+.exe
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
declare -A names=(
    [kernel32]='GetModuleHandleW@4 GetCommandLineW@0 ExitProcess@4'
    [user32]='RegisterClassW@4 CreateWindowExW@48 DestroyWindow@4 DefWindowProcW@16 SendMessageW@16 GetMessageW@16
        DispatchMessageW@4 TranslateMessage@4 GetClientRect@8 GetWindowRect@8 GetParent@4 SetParent@8 MoveWindow@24
        IsWindow@4 UpdateWindow@4 SetWindowTextW@8 GetWindowTextW@12 GetWindowTextLengthW@4'
    [comctl32]='InitCommonControlsEx@4 CreateStatusWindowW@16 CreateToolbarEx@52 ImageList_GetImageCount@4'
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
        -Wall -Wextra -Wno-missing-field-initializers -Wno-missing-braces -Wno-int-conversion -Werror -c "$(dirname "$0")/windows_bars.c" -o "$tmp/main.obj"
    lld-link /machine:$link /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:windows /out:"$out" "$tmp/main.obj" "$tmp"/*.lib
done
