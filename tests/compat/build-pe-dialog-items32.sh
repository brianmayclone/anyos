#!/usr/bin/env bash
# Build the dialog item probe for x86 without a Windows SDK.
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
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 ExitProcess@4 GetLastError@0 LocalAlloc@8 LocalFree@4 LocalLock@4 LocalUnlock@4 \
    GetProfileIntA@12 WriteProfileStringA@12
imports user32 CreateWindowExA@48 DestroyWindow@4 EnableWindow@8 GetWindowRect@8 SetDlgItemInt@16 \
    GetDlgItemInt@16 SetDlgItemTextA@12 CheckRadioButton@16 IsDlgButtonChecked@8 GetNextDlgGroupItem@12 \
    BeginDeferWindowPos@4 DeferWindowPos@32 EndDeferWindowPos@4 GetDC@4 ReleaseDC@8
imports gdi32 SetTextColor@8 GetTextColor@4 SetBkColor@8 GetBkColor@4 SetBkMode@8 GetBkMode@4
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_dialog_items32.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no /out:"$1" \
    "$work/test.obj" "$work"/*.lib
