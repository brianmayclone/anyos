#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-sibling-order.sh OUT32 OUT64. MINGW_INCLUDE is the folder of windows.h.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 GetModuleHandleW@4 >"$tmp/kernel32.def"
printf '%s\n' 'LIBRARY GDI32.dll' EXPORTS CreateSolidBrush@4 DeleteObject@4 >"$tmp/gdi32.def"
printf '%s\n' 'LIBRARY USER32.dll' EXPORTS DefWindowProcW@16 GetWindow@8 GetWindowLongW@8 BeginPaint@8 EndPaint@8 GetClientRect@8 FillRect@12 CreateWindowExW@48 RegisterClassW@4 SetWindowPos@28 ShowWindow@8 SetTimer@16 GetMessageW@16 DispatchMessageW@4 SetWindowLongW@12 SetLayeredWindowAttributes@16 UpdateWindow@4 >"$tmp/user32.def"
for target in i686 x86_64; do
    arch=i386 output=$1 flags=(/safeseh:no /entry:start)
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2 flags=(/entry:start)
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for def in "$tmp"/*.def; do llvm-dlltool -m "$arch" -k -d "$def" -l "${def%.def}.lib"; done
    clang --target="$target-w64-windows-gnu" -isystem "${MINGW_INCLUDE:-/usr/share/mingw-w64/include}" -Os -ffreestanding -fno-builtin \
        -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror -c "$(dirname "$0")/windows_sibling_order.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /subsystem:windows "${flags[@]}" /out:"$output" "$tmp/test.obj" "$tmp"/*.lib
done
