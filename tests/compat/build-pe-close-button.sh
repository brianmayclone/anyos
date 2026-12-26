#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-close-button.sh PE32.exe PE32+.exe
set -euo pipefail
here=$(dirname "$0")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # target, link machine, dlltool machine, output, extra linker flag
    local dir=$work/$3 name dll
    mkdir "$dir"
    declare -A api=(
        [kernel32]="GetModuleHandleA@4 ExitProcess@4 Sleep@4"
        [user32]="RegisterClassW@4 CreateWindowExW@48 DefWindowProcW@16 SendMessageW@16 PeekMessageW@20 DispatchMessageW@4 IsWindow@4 SetWindowTextW@8"
    )
    for dll in "${!api[@]}"; do
        printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll" >"$dir/$dll.def"
        for name in ${api[$dll]}; do
            [ "$3" = i386 ] || name=${name%@*}
            printf ' %s\n' "$name" >>"$dir/$dll.def"
        done
        llvm-dlltool -k -m "$3" -d "$dir/$dll.def" -l "$dir/$dll.lib"
    done
    clang --target="$1" -O2 -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$here/windows_close_button.c" -o "$dir/test.obj"
    lld-link /machine:"$2" /nodefaultlib ${5:-} /entry:mainCRTStartup /subsystem:console /out:"$4" "$dir/test.obj" "$dir"/*.lib
}
build i686-pc-windows-msvc x86 i386 "$1" /safeseh:no
build x86_64-pc-windows-msvc x64 i386:x86-64 "$2"
