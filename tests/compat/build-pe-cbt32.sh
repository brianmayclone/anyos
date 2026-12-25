#!/usr/bin/env bash
# Build the window creation hook probe for x86 without a Windows SDK.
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
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 GetCurrentThreadId@0 ExitProcess@4 GetModuleHandleA@4
imports user32 RegisterClassW@4 CreateWindowExW@48 DefWindowProcW@16 DestroyWindow@4 IsWindow@4 \
    SetFocus@4 GetFocus@0 SetWindowLongW@12 CallWindowProcW@20 SetWindowsHookExW@16 \
    UnhookWindowsHookEx@4 CallNextHookEx@16 CallMsgFilterW@8 SendMessageW@16
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_cbt.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no /out:"$1" \
    "$work/test.obj" "$work"/*.lib
