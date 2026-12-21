#!/usr/bin/env bash
# Build the registered child paint probe without a Windows SDK.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    {
        printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
        printf ' %s\n' "$@"
    } > "$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 LoadLibraryA GetProcAddress GetModuleHandleA GetCurrentThreadId GetLastError Sleep ExitProcess CreateThread WaitForSingleObject GetExitCodeThread CloseHandle
imports user32 RegisterClassExW CreateWindowExW DefWindowProcW DestroyWindow GetDC \
    SetLayeredWindowAttributes GetLayeredWindowAttributes AttachThreadInput GetActiveWindow SetActiveWindow EnumWindows EnumChildWindows EnumThreadWindows ChildWindowFromPoint ChildWindowFromPointEx ClientToScreen WindowFromPoint SetParent GetParent SetFocus GetFocus \
    SetScrollRange GetScrollRange SetScrollPos GetScrollPos SetScrollInfo GetScrollInfo \
    ReleaseDC MoveWindow SetWindowPos GetClientRect GetWindowRect InvalidateRect PeekMessageW TranslateMessage DispatchMessageW BeginPaint EndPaint FillRect \
    GetKeyState GetKeyboardState PostMessageW ShowWindow GetWindowLongPtrW IsWindowVisible TrackMouseEvent GetCursorPos SendMessageW
imports gdi32 GetObjectType GetDeviceCaps CreateSolidBrush DeleteObject TextOutW CreateDIBSection SelectObject CreateCompatibleDC DeleteDC SetTextColor GetTextColor IntersectClipRect
extra=()
if [[ ${2:-} == --composition || ${2:-} == --sprites ]]; then
    imports combase RoInitialize RoUninitialize RoActivateInstance
    extra+=(-DTEST_COMPOSITION)
fi
if [[ ${2:-} == --sprites ]]; then extra+=(-DTEST_SPRITES); fi
if [[ ${2:-} == --layer ]]; then extra+=(-DTEST_LAYER); fi
if [[ ${2:-} == --print ]]; then extra+=(-DTEST_PRINT); fi
if [[ ${2:-} == --aligned ]]; then extra+=(-DTEST_ALIGNED); fi
if [[ ${2:-} == --mouse ]]; then extra+=(-DTEST_MOUSE); fi
if [[ ${2:-} == --comma ]]; then extra+=(-DTEST_KEYBOARD -DTEST_COMMA); fi
if [[ ${2:-} == --ctrl ]]; then extra+=(-DTEST_KEYBOARD -DTEST_CTRL); fi
if [[ ${2:-} == --keyboard ]]; then extra+=(-DTEST_KEYBOARD); fi
if [[ ${2:-} == --unicode ]]; then extra+=(-DTEST_KEYBOARD -DTEST_UNICODE); fi
if [[ ${2:-} == --caps-lock ]]; then extra+=(-DTEST_KEYBOARD -DTEST_CAPS_LOCK); fi
clang "${extra[@]}" --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_child_paint.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/test.obj" "$work"/*.lib
