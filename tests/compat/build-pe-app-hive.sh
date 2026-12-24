#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-app-hive.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # machine target arch out
    local libs=()
    while read -r dll names; do
        [[ $1 == x64 ]] && names=$(sed 's/@[0-9]*//g' <<<"$names")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $names >"$work/$dll.def"
        llvm-dlltool -m "$3" -k -d "$work/$dll.def" -l "$work/$dll.lib"
        libs+=("$work/$dll.lib")
    done <<'L'
kernel32 ExitProcess@4 TerminateProcess@8 GetLastError@0 GetCommandLineW@0 GetModuleFileNameW@12 CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 CloseHandle@4 CreateFileW@28 ReadFile@20 WriteFile@20 DeleteFileW@4 GetTickCount@0
advapi32 RegLoadAppKeyW@20 RegOpenKeyExW@20 RegCreateKeyExW@36 RegSetValueExW@24 RegQueryValueExW@24 RegDeleteValueW@8 RegDeleteTreeW@8 RegDeleteKeyW@8 RegRenameKey@12 RegEnumKeyExW@32 RegQueryInfoKeyW@48 RegFlushKey@4 RegCloseKey@4
L
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_app_hive.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$4" \
        "$work/test.obj" "${libs[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
