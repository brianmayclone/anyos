#!/usr/bin/env bash
# Build the probe for style changes after the creation of a window, PE32.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    { printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"; printf ' %s\n' "$@"; } > "$work/$dll.def"
    llvm-dlltool -k -m i386 -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 GetModuleHandleA@4 ExitProcess@4 Sleep@4 GetLastError@0 SetLastError@4
imports user32 RegisterClassW@4 CreateWindowExW@48 DefWindowProcW@16 PeekMessageW@20 DispatchMessageW@4 ShowWindow@8 IsZoomed@4 GetSystemMetrics@4 \
    IsWindowVisible@4 SetWindowPos@28 SetWindowLongW@12 GetWindowLongW@8 GetWindowRect@8 GetClientRect@8 AdjustWindowRectEx@16 DestroyWindow@4
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_style_change.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/test.obj" "$work"/*.lib
