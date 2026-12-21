#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 ExpandEnvironmentStringsA@12 GetEnvironmentVariableA@12 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS LoadStringA@16 CreateDialogParamA@20 DialogBoxParamA@20 DestroyWindow@4 EndDialog@8 SendDlgItemMessageA@20 >"$work/user32.def"
printf '%s\n' GetDC@4 ReleaseDC@8 >>"$work/user32.def"
printf '%s\n' 'LIBRARY gdi32.dll' EXPORTS TranslateCharsetInfo@12 GetTextExtentPoint32A@16 GetTextExtentPoint32W@16 >"$work/gdi32.def"
for dll in kernel32 user32 gdi32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
printf '%s\n' 'STRINGTABLE' 'BEGIN' '  39 L"AéB"' 'END' >"$work/text.rc"
cat >>"$work/text.rc" <<'RC'
101 DIALOG 0, 0, 120, 60
CAPTION "Modeless"
BEGIN
    LTEXT "Test", 201, 4, 4, 80, 14
END
PROMPT DIALOG 0, 0, 120, 60
CAPTION "Modal"
BEGIN
END
RC
llvm-rc /c 65001 /fo "$work/text.res" "$work/text.rc"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_string32.c" -o "$work/text.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/text.obj" "$work/text.res" "$work/kernel32.lib" "$work/user32.lib" "$work/gdi32.lib"
