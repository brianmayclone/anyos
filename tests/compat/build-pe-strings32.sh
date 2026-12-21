#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
extra=()
if [[ ${2:-x86} == x64 || ${2:-x86} == fixed64 ]]; then
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS WideCharToMultiByte GetLastError SetLastError lstrlenA lstrlenW lstrcpynA lstrcpynW lstrcpyA lstrcpyW lstrcatA lstrcatW ExitProcess >"$work/kernel32.def"
    llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
    target=x86_64
    machine=x64
else
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS WideCharToMultiByte@32 GetLastError@0 SetLastError@4 lstrlenA@4 lstrlenW@4 lstrcpynA@12 lstrcpynW@12 lstrcpyA@8 lstrcpyW@8 lstrcatA@8 lstrcatW@8 GetVersion@0 GetWindowsDirectoryW@8 ExitProcess@4 >"$work/kernel32.def"
    llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    printf '%s\n' 'LIBRARY USER32.dll' EXPORTS wsprintfW wsprintfA wvsprintfW@12 wvsprintfA@12 CallWindowProcW@20 IsWindow@4 >"$work/user32.def"
    printf '%s\n' 'LIBRARY SHELL32.dll' EXPORTS SHGetFileInfoW@20 >"$work/shell32.def"
    printf '%s\n' 'LIBRARY api-ms-win-crt-string-l1-1-0.dll' EXPORTS strlen wcslen strcpy strncpy \
        wcscpy strcmp wcscmp strcat wcscat _strdup >"$work/strings.def"
    printf '%s\n' 'LIBRARY api-ms-win-crt-private-l1-1-0.dll' EXPORTS memchr strchr strrchr wcschr strstr >"$work/private.def"
    printf '%s\n' 'LIBRARY api-ms-win-crt-heap-l1-1-0.dll' EXPORTS free >"$work/heap.def"
    for lib in user32 shell32 strings private heap; do
        llvm-dlltool -m i386 -k -d "$work/$lib.def" -l "$work/$lib.lib"
        extra+=("$work/$lib.lib")
    done
    target=i686
    machine=x86
fi
clang --target="$target"-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_strings32.c" -o "$work/strings.obj"
flags=()
if [[ ${2:-x86} == fixed32 || ${2:-x86} == fixed64 ]]; then
    flags=(/fixed /base:0x400000)
fi
lld-link "${flags[@]}" /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/strings.obj" "$work/kernel32.lib" "${extra[@]}"
