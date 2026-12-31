#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-peer-windows.sh [OUT64 [OUT32]]
set -euo pipefail
out64=${1:-peerwin64.exe} out32=${2:-}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    [[ $machine == i386 ]] || sed -i -E 's/@[0-9]+$//' "$work/$dll.def"
    llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
build() {
    local target=$1 machine=$2 long=$3 out=$4
    library kernel32 ExitProcess@4 GetCommandLineW@0 GetModuleFileNameW@12 CreateProcessW@40 WaitForSingleObject@8 \
        GetExitCodeProcess@8 GetExitCodeThread@8 CreateThread@24 CloseHandle@4 GetCurrentProcessId@0 \
        GetCurrentThreadId@0 GetLastError@0 SetLastError@4 Sleep@4 GetTickCount@0 ExitThread@4
    library user32 "Get$long@8" "Set$long@12" RegisterClassExW@4 CreateWindowExW@48 DefWindowProcW@16 PeekMessageW@20 GetMessageW@16 DispatchMessageW@4 \
        DestroyWindow@4 IsWindow@4 IsWindowVisible@4 GetWindowThreadProcessId@8 GetClassNameW@12 GetWindowRect@8 \
        GetClientRect@8 ClientToScreen@8 GetAncestor@8 PostMessageW@16 SendMessageW@16 SendNotifyMessageW@16 \
        SendMessageTimeoutW@28 InSendMessage@0 ReplyMessage@4 GetParent@4 GetKeyboardState@4 SetKeyboardState@4 GetKeyState@4 \
        SetParent@8 SetWindowPos@28 ShowWindow@8 BeginPaint@8 FillRect@12 InvalidateRect@12 EndPaint@8
    library gdi32 CreateSolidBrush@4 DeleteObject@4
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_peer_windows.c" -o "$work/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/user32.lib" "$work/gdi32.lib"
}
build x86_64 i386:x86-64 WindowLongPtrW "$out64"
[[ -z $out32 ]] || build i686 i386 WindowLongW "$out32"
