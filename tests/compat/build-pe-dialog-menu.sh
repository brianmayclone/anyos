#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:?PE64 output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 GetModuleHandleA ExitProcess GetLastError
imports user32 CreateDialogParamW GetDlgItem GetMenu GetSubMenu IsMenu GetMenuItemCount \
    GetMenuItemID GetMenuItemRect ClientToScreen ShowWindow SendMessageW DestroyWindow RegisterClassExW CreateMenu SetMenu AppendMenuW DestroyMenu
cat >"$work/dialog.rc" <<'EOF'
201 MENU
BEGIN
    POPUP "&File"
    BEGIN
        MENUITEM "&Apply", 407
    END
END
101 DIALOGEX 0, 0, 160, 80
STYLE 0x80c80040
CAPTION "Menu test"
MENU 201
FONT 8, "MS Shell Dlg"
BEGIN
    PUSHBUTTON "Test", 51, 10, 10, 60, 16
END
102 DIALOGEX 0, 0, 160, 80
STYLE 0x80c80040
CLASS "RejectMenu"
MENU 201
FONT 8, "MS Shell Dlg"
BEGIN
END
EOF
llvm-rc /fo "$work/dialog.res" "$work/dialog.rc"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_dialog_menu.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /timestamp:0 /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/test.obj" "$work/dialog.res" "$work"/*.lib
