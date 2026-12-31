#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-popup64.exe}
case ${2:-64} in
    32) machine=x86; target=i686; arch=i386 ;;
    64) machine=x64; target=x86_64; arch=i386:x86-64 ;;
    *) exit 2 ;;
esac
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    local symbols=("$@")
    if [[ $machine == x64 ]]; then symbols=("${symbols[@]%%@*}"); fi
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${symbols[@]}" >"$work/$dll.def"
    llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess@4 GetLastError@0
library user32 RegisterClassExW@4 CreateWindowExW@48 DefWindowProcW@16 DestroyWindow@4 PeekMessageW@20 PostMessageW@16 \
    GetForegroundWindow@0 SetTimer@16 KillTimer@8 CreatePopupMenu@0 AppendMenuW@16 DestroyMenu@4 GetMenuState@12 CheckMenuRadioItem@20 \
    TrackPopupMenu@28 TrackPopupMenuEx@24 EndMenu@0
clang --target=$target-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_popup_menu.c" -o "$work/test.obj"
lld-link /machine:$machine /nodefaultlib /entry:mainCRTStartup /subsystem:windows /out:"$out" "$work/test.obj" \
    "$work/kernel32.lib" "$work/user32.lib"
