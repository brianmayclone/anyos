#!/usr/bin/env bash
# Build the probe for Win64 style changes after the creation of a window.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    { printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"; printf ' %s\n' "$@"; } > "$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 GetModuleHandleA ExitProcess Sleep GetLastError SetLastError
imports user32 RegisterClassW CreateWindowExW DefWindowProcW PeekMessageW DispatchMessageW ShowWindow IsZoomed GetSystemMetrics \
    IsWindowVisible SetWindowPos SetWindowLongPtrW GetWindowLongPtrW GetWindowRect GetClientRect AdjustWindowRectEx DestroyWindow
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_style_change.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/test.obj" "$work"/*.lib
