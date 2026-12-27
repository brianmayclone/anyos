#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-open-shortcut.sh PE32.exe PE32+.exe
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
declare -A names=(
    [kernel32]='CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 CloseHandle@4 GetModuleFileNameW@12
        GetCommandLineW@0 GetCurrentDirectoryW@8 CreateFileW@28 WriteFile@20 DeleteFileW@4 GetFileAttributesW@4
        GetLastError@0 Sleep@4 lstrcmpiW@8 ExitProcess@4'
    [shell32]='ShellExecuteExW@4 ShellExecuteExA@4'
    [ole32]='CoInitializeEx@8 CoCreateInstance@20'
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
        -Wall -Wextra -Wno-missing-field-initializers -Werror -c "$(dirname "$0")/windows_open_shortcut.c" -o "$tmp/main.obj"
    lld-link /machine:$link /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$tmp/main.obj" "$tmp"/*.lib
done
