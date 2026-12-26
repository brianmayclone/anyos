#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-new-console.sh OUT32.exe OUT64.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # machine triple dlltool output
    names='ExitProcess@4 GetCommandLineA@0 GetModuleFileNameA@12 AllocConsole@0 FreeConsole@0 GetStdHandle@4 GetLastError@0
        Sleep@4 SetConsoleTitleA@4 WriteFile@20 ReadFile@20 CloseHandle@4 GetConsoleMode@8 CreatePipe@16
        WaitForSingleObject@8 GetExitCodeProcess@8 CreateProcessA@40 GetConsoleScreenBufferInfo@8 GetConsoleProcessList@8
        GetCurrentProcessId@0 GetNumberOfConsoleInputEvents@8 FlushConsoleInputBuffer@4 PeekConsoleInputW@16'
    [[ $1 == x64 ]] && names=$(sed 's/@[0-9]*//g' <<<"$names")
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS $names >"$work/kernel32.def"
    llvm-dlltool -m "$3" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_new_console.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
        /out:"$4" "$work/test.obj" "$work/kernel32.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
