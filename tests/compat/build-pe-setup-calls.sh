#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-setup-calls.sh PE32.exe PE32+.exe [--shell-elevation]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32="IsWow64GuestMachineSupported@8 ExitProcess@4 GetLastError@0 GetFileAttributesW@4 RemoveDirectoryW@4 lstrcmpiW@8"
user32="CreateWindowExW@48 DestroyWindow@4 GetSystemMetrics@4 GetSysColor@4 SystemParametersInfoW@16 GetDC@4
    ReleaseDC@8 DestroyIcon@4 SetScrollPos@16 ShutdownBlockReasonCreate@8 ShutdownBlockReasonDestroy@4
    DisableProcessWindowsGhosting@0"
gdi32="SetViewportOrgEx@16 GetViewportOrgEx@8 DeleteObject@4"
comctl32="ImageList_GetImageCount@4 ImageList_GetIcon@12 ImageList_Create@20 ImageList_Destroy@4 InitializeFlatSB@4 FlatSB_SetScrollRange@20 FlatSB_SetScrollPos@16 FlatSB_GetScrollPos@8"
shell32="SHGetImageList@12 SHGetStockIconInfo@12 SHPathPrepareForWriteW@16"
uxtheme="HitTestThemeBackground@40 GetThemeInt@20 GetThemeMargins@28 GetThemeTextExtent@36 GetThemeSysFont@12
    GetThemeSysSize@8 GetThemeSysColor@8 GetThemeSysColorBrush@8 DrawThemeParentBackground@12
    IsThemeDialogTextureEnabled@4 EnableTheming@4"
source_file=windows_setup_calls.c
dlls=(kernel32 user32 gdi32 comctl32 shell32 uxtheme)
if [[ $# == 3 && $3 == --shell-elevation ]]; then
    source_file=windows_shell_elevation.c
    dlls=(kernel32 shell32 advapi32)
    kernel32="ExitProcess@4 GetLastError@0 CloseHandle@4 OutputDebugStringA@4"
    shell32="ShellExecuteExA@4 ShellExecuteExW@4"
    advapi32="OpenProcessToken@12 GetTokenInformation@20"
elif [[ $# != 2 ]]; then
    exit 2
fi
build() { # link target machine out
    local dll list libraries=()
    for dll in "${dlls[@]}"; do
        list=${!dll}
        [[ $1 == x64 ]] && list=$(sed 's/@[0-9]*//g' <<<"$list")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list >"$work/$dll.def"
        llvm-dlltool -m "$3" -k -d "$work/$dll.def" -l "$work/$dll.lib"
        libraries+=("$work/$dll.lib")
    done
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/$source_file" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$4" "$work/test.obj" "${libraries[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
