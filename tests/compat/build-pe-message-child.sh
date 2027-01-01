#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-message-child.sh [OUT64 [OUT32]]
set -euo pipefail
out64=${1:-msgchild64.exe} out32=${2:-}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll" EXPORTS "$@" >"$work/$dll.def"
    [[ $machine == i386 ]] || sed -i -E 's/@[0-9]+$//' "$work/$dll.def"
    llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
build() {
    local target=$1 machine=$2 out=$3
    library kernel32.dll ExitProcess@4 GetModuleHandleW@4 Sleep@4
    library gdi32.dll CreateSolidBrush@4
    library user32.dll RegisterClassExW@4 CreateWindowExW@48 DefWindowProcW@16 SendMessageW@16 SetParent@8 GetParent@4 GetClassNameW@12 \
        GetAncestor@8 IsChild@8 GetWindow@8 IsWindow@4 IsWindowVisible@4 ShowWindow@8 InvalidateRect@12 SetWindowPos@28 GetClientRect@8 \
        ClientToScreen@8 DestroyWindow@4 PeekMessageW@20 DispatchMessageW@4
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_message_child.c" -o "$work/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.dll.lib" "$work/gdi32.dll.lib" "$work/user32.dll.lib"
}
build x86_64 i386:x86-64 "$out64"
[[ -z $out32 ]] || build i686 i386 "$out32"
