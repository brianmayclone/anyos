#!/usr/bin/env bash
# Build the probe for regions of Win64 windows that take over their frame.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    { printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"; printf ' %s\n' "$@"; } > "$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 GetModuleHandleA ExitProcess Sleep
imports user32 RegisterClassW CreateWindowExW DefWindowProcW PeekMessageW DispatchMessageW ShowWindow DestroyWindow \
    GetWindowRect GetClientRect SetWindowPos SetWindowRgn GetWindowRgn GetSystemMetrics
imports gdi32 CreateRectRgn EqualRgn
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_chrome_region.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/test.obj" "$work"/*.lib
