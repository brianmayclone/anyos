#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:?expected output EXE path}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    lld-link /lib /machine:x64 "/def:$work/$dll.def" "/out:$work/$dll.lib"
}
library kernel32 ExitProcess GetLastError GlobalAlloc GlobalLock GlobalUnlock LocalFree GetTickCount
library user32 CreatePopupMenu GetSubMenu GetDC DestroyMenu GetMenuItemCount InsertMenuItemW InsertMenuItemA \
    SetMenuItemInfoW GetMenuItemInfoW GetMenuItemInfoA GetMenuStringA SetMenuDefaultItem GetMenuDefaultItem \
    GetMenuItemID ScrollDC CharUpperBuffW CharLowerBuffW CharUpperBuffA SubtractRect GetKeyNameTextW \
    IsCharAlphaA IsCharUpperA PackDDElParam UnpackDDElParam FreeDDElParam \
    MapVirtualKeyW GetKeyboardLayout IsCharAlphaW IsCharAlphaNumericW IsCharUpperW IsCharLowerW IsCharLowerA GetKeyNameTextA MapVirtualKeyExW GetKeyboardLayoutNameW GetKeyboardLayoutNameA IsGUIThread GetLastInputInfo CalculatePopupWindowPosition
library gdi32 CreateRectRgn CreateCompatibleDC CreateCompatibleBitmap SelectObject CreatePolygonRgn \
    CreateRoundRectRgn CreateFontA DeleteObject GetRgnBox PtInRegion GetClipBox ExcludeClipRect InvertRgn \
    DeleteDC PatBlt BitBlt StretchBlt CreateSolidBrush GetPixel SetPixel
library shlwapi StrChrW StrStrW StrStrIW StrDupW StrToIntW StrToIntExA PathIsFileSpecW PathCompactPathExW \
    PathRemoveBackslashW PathRemoveBlanksW UrlEscapeW UrlGetPartW UrlCanonicalizeW SHCreateThreadRef \
    SHSetThreadRef SHGetThreadRef
library shell32 DragQueryFileW DragQueryFileA DragQueryPoint DragFinish
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fshort-wchar -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_user_helpers64.c" -o "$work/probe.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$out" \
    "$work/probe.obj" "$work"/{kernel32,user32,gdi32,shlwapi,shell32}.lib
