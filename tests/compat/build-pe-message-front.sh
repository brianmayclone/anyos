#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-message-front.sh OUT32 OUT64 [MB_TASKMODAL|MB_SYSTEMMODAL|MB_TOPMOST|MB_DEFBUTTON2|owned]
set -euo pipefail
mode=${3:-MB_TASKMODAL}
case "$mode" in
    MB_TASKMODAL|MB_SYSTEMMODAL|MB_TOPMOST) ;;
    MB_DEFBUTTON2) mode='(MB_TASKMODAL|MB_DEFBUTTON2)' ;;
    owned) mode='(MB_YESNOCANCEL|MB_DEFBUTTON2)' ;;
    *) echo "Invalid message box mode" >&2; exit 2 ;;
esac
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
    library kernel32.dll ExitProcess@4 CreateThread@24 GetExitCodeThread@8 Sleep@4 GetTickCount@0
    library user32.dll MsgWaitForMultipleObjects@20 CreateWindowExW@48 MessageBoxA@16 PeekMessageW@20 DispatchMessageW@4
    clang -DBOX_MODE="$mode" --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_message_front.c" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /safeseh:no /out:"$out" \
        "$tmp/test.obj" "$tmp/kernel32.dll.lib" "$tmp/user32.dll.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
