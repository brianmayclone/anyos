#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY comctl32.dll' EXPORTS CreatePropertySheetPageW@4 DestroyPropertySheetPage@4 PropertySheetW@4 >"$tmp/comctl32.def"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS SendDlgItemMessageW@20 GetDlgItemTextW@16 SetWindowLongW@12 PostMessageW@16 GetParent@4 >"$tmp/user32.def"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetModuleHandleW@4 >"$tmp/kernel32.def"
for dll in comctl32 user32 kernel32; do
    llvm-dlltool -m i386 -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
done
for id in 101 102; do
    cat >>"$tmp/wizard.rc" <<RC
$id DIALOGEX 0, 0, 200, 80
STYLE 0x80C000C8
FONT 8, "MS Shell Dlg"
BEGIN
    LTEXT "Page $id", 11, 6, 6, 160, 12
    CONTROL "", 12, "RichEdit20W", 0x50000804, 6, 22, 160, 45
END
RC
done
llvm-rc /fo "$tmp/wizard.res" "$tmp/wizard.rc"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_wizard32.c" -o "$tmp/wizard.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$1" "$tmp/wizard.obj" "$tmp/wizard.res" "$tmp"/*.lib
