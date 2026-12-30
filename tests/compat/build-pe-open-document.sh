#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-open-document.sh PE32.exe PE32+.exe
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
declare -A names=(
    [kernel32]='WaitForSingleObject@8 GetExitCodeProcess@8 CloseHandle@4 GetModuleFileNameW@12
        GetCommandLineW@0 CreateFileW@28 WriteFile@20 DeleteFileW@4 GetLastError@0 ExitProcess@4
        CreateDirectoryW@8 RemoveDirectoryW@4 CopyFileW@12 DuplicateHandle@28'
    [shell32]='ShellExecuteExW@4 ShellExecuteExA@4 ShellExecuteW@24 SHParseDisplayName@20'
    [ole32]='CoInitializeEx@8'
    [advapi32]='RegCreateKeyExW@36 RegSetValueExW@24 RegCloseKey@4 RegDeleteTreeW@8 OpenProcessToken@12
        CreateRestrictedToken@36 CreateProcessAsUserW@44'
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
        -Wall -Wextra -Wno-missing-field-initializers -Werror -c "$(dirname "$0")/windows_open_document.c" -o "$tmp/main.obj"
    lld-link /machine:$link /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$tmp/main.obj" "$tmp"/*.lib
done
