#!/usr/bin/env bash
# Build the Win64 modeless dialog probe without a Windows SDK.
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
imports kernel32 GetModuleHandleA ExitProcess GetProcessHeap HeapAlloc HeapFree GetLastError LoadLibraryA GetProcAddress
imports user32 RegisterClassExA SetWindowTextA GetWindowTextA GetWindowTextW RegisterClassExW DefDlgProcA GetDlgCtrlID SetDlgItemTextW GetDlgItemTextW DialogBoxParamW DialogBoxIndirectParamW EndDialog PostMessageW IsWindowEnabled CreateDialogIndirectParamW CreateDialogParamW GetDlgItem GetWindowLongPtrW \
    SetWindowLongPtrW DestroyWindow SendMessageW GetWindowRect MapWindowPoints GetKeyState GetKeyboardState \
    SendDlgItemMessageW CheckDlgButton IsDlgButtonChecked ChangeWindowMessageFilterEx \
    CreateDialogParamA DialogBoxParamA GetDlgItemTextA SetDlgItemTextA SendDlgItemMessageA MapDialogRect \
    SetParent GetParent GetAncestor IsChild IsIconic IsZoomed GetAutoRotationState \
    GetSystemMenu IsMenu GetMenuItemCount GetMenuItemID EnableMenuItem DeleteMenu
imports comctl32 SetWindowSubclass GetWindowSubclass RemoveWindowSubclass DefSubclassProc
cat >"$work/test.rc" <<EOF
77 DIALOGEX 0,0,140,80
STYLE 0x80000040
CAPTION "Modeless"
FONT 8, "MS Shell Dlg"
BEGIN
    DEFPUSHBUTTON "OK", 10, 10, 10, 60, 16
    AUTOCHECKBOX "Check", 11, 10, 34, 60, 16
END
78 DIALOG 0,0,180,120
STYLE 0x80000040
CLASS "AppDialog"
CAPTION "Custom"
FONT 8, "MS Shell Dlg"
BEGIN
END
79 DIALOG 0,0,180,120
STYLE 0x80000040
CLASS "NarrowDialog"
CAPTION "Custom"
FONT 8, "MS Shell Dlg"
BEGIN
END
EOF
llvm-rc /fo "$work/test.res" "$work/test.rc"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_modeless.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/test.obj" "$work/test.res" "$work"/*.lib
