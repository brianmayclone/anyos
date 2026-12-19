#!/usr/bin/env bash
# Build the Win64 thread message hook probe without a Windows SDK.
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
imports kernel32 GetCurrentThreadId ExitProcess GetModuleHandleA
imports user32 SetWindowsHookExW SetWindowsHookExA UnhookWindowsHookEx CallNextHookEx \
    PostMessageW SendMessageW PeekMessageW CreateDialogIndirectParamW DestroyWindow
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_hooks.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/test.obj" "$work"/*.lib
