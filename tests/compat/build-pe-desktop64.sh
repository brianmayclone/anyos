#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    dll=$1; shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess GetTickCount Sleep CreateFileW CloseHandle GetFileInformationByHandle VirtualAlloc VirtualFree GetLastError LoadLibraryW GetProcAddress
library ntdll NtQueryVolumeInformationFile NtQueryInformationFile
library ole32 CoInitializeEx CoCreateInstance CoSetProxyBlanket
library oleaut32 SysAllocString SysFreeString
library user32 SendMessageW PostMessageW IsWindow RegisterClassExW CreateWindowExW DefWindowProcW DestroyWindow \
    ShowWindow GetClientRect PeekMessageW DispatchMessageW CreateMenu CreatePopupMenu GetMenu GetSubMenu AppendMenuW \
    SetMenu IsMenu CreateDialogIndirectParamW MapDialogRect
library comctl32 TaskDialogIndirect
library ucrtbase memcpy memset strpbrk strtok wcspbrk strcmp _itoa mbstowcs hypot expm1 log1p erf rint \
    fopen_s fwrite fflush fclose _fileno remove _filelength _chsize_s
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_desktop64.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work"/*.obj "$work"/*.lib
