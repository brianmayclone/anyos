#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-peerwin64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess GetCommandLineW GetModuleFileNameW CreateProcessW WaitForSingleObject \
    GetExitCodeProcess GetExitCodeThread CreateThread CloseHandle GetCurrentProcessId GetCurrentThreadId GetLastError SetLastError Sleep
library user32 RegisterClassExW CreateWindowExW DefWindowProcW PeekMessageW GetMessageW DispatchMessageW \
    DestroyWindow IsWindow IsWindowVisible GetWindowThreadProcessId GetClassNameW GetWindowRect GetClientRect \
    ClientToScreen GetAncestor GetWindowLongPtrW SetWindowLongPtrW PostMessageW SendMessageW SendNotifyMessageW \
    SendMessageTimeoutW InSendMessage GetParent GetKeyboardState SetKeyboardState GetKeyState SetParent SetWindowPos ShowWindow BeginPaint EndPaint FillRect InvalidateRect
library gdi32 CreateSolidBrush DeleteObject
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_peer_windows.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" \
    "$work/kernel32.lib" "$work/user32.lib" "$work/gdi32.lib"
