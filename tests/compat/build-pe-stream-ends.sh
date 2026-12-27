#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-stream-ends.sh PE32.exe PE32+.exe
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
declare -A names=(
    [kernel32]='ExitProcess@4 GetStdHandle@4 GetFileType@4 GetLastError@0 GetTickCount@0 Sleep@4 GetConsoleMode@8 ReadConsoleW@20 ReadConsoleA@20 SetConsoleTextAttribute@8 ReadFile@20 WriteFile@20 CreateFileW@28 CloseHandle@4 GetCommandLineW@0 GetModuleFileNameW@12 CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 GlobalAlloc@8 GlobalLock@4 GlobalUnlock@4'
    [user32]='CreateWindowExW@48 DestroyWindow@4 OpenClipboard@4 EmptyClipboard@0 SetClipboardData@8 CloseClipboard@0'
)
for bits in 32 64; do
    if [[ $bits == 32 ]]; then machine=i386 target=i686 link=x86 out=$1; else machine=i386:x86-64 target=x86_64 link=x64 out=$2; fi
    for dll in "${!names[@]}"; do
        list=${names[$dll]}
        if [[ $bits == 64 ]]; then list=$(sed 's/@[0-9]*//g' <<<"$list"); fi
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list >"$tmp/$dll.def"
        llvm-dlltool -m $machine -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    done
    clang --target=$target-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar -mno-stack-arg-probe \
        -Wall -Wextra -Wno-missing-field-initializers -Wno-missing-braces -Wno-int-conversion -Werror -c "$(dirname "$0")/windows_stream_ends.c" -o "$tmp/main.obj"
    lld-link /machine:$link /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$tmp/main.obj" "$tmp"/*.lib
done
