#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-console-window.sh OUT32.exe OUT64.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # machine triple dlltool output extra names
    names='ExitProcess@4 GetCommandLineA@0 AllocConsole@0 FreeConsole@0 GetStdHandle@4 GetLastError@0 SetConsoleMode@8
        SetConsoleTitleA@4 WriteFile@20 Sleep@4 GetConsoleScreenBufferInfo@8 SetConsoleScreenBufferSize@8
        SetConsoleWindowInfo@12 SetConsoleCursorPosition@8 CreateThread@24 CreateFileA@28 CloseHandle@4 GetConsoleMode@8
        ReadConsoleInputA@16 GetNumberOfConsoleInputEvents@8 GetCurrentConsoleFontEx@12 WaitForSingleObject@8 WaitForMultipleObjects@16 CreateEventA@16 SetEvent@4 '$5
    [[ $1 == x64 ]] && names=$(sed 's/@[0-9]*//g' <<<"$names")
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS $names >"$work/kernel32.def"
    llvm-dlltool -m "$3" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_console_window.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:windows /timestamp:0 \
        /out:"$4" "$work/test.obj" "$work/kernel32.lib"
}
build x86 i686 i386 "$1" 'WriteConsoleOutputCharacterA@20'
build x64 x86_64 i386:x86-64 "$2" ''
