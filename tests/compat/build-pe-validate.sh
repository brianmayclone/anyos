#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess Sleep >"$tmp/kernel32.def"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS RegisterClassExA CreateWindowExA InvalidateRect ValidateRect GetUpdateRgn GetUpdateRect BeginPaint EndPaint \
    PeekMessageW PostMessageW PostQuitMessage >"$tmp/user32.def"
printf '%s\n' 'LIBRARY gdi32.dll' EXPORTS CreateRectRgn PtInRegion GetRgnBox DeleteObject >"$tmp/gdi32.def"
for dll in kernel32 user32 gdi32; do
    llvm-dlltool -m i386:x86-64 -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -O2 -c "$(dirname "$0")/windows_validate.c" -o "$tmp/test.obj"
lld-link /entry:mainCRTStartup /subsystem:console /nodefaultlib /out:"${1:?output executable}" \
    "$tmp/test.obj" "$tmp/kernel32.lib" "$tmp/user32.lib" "$tmp/gdi32.lib"
