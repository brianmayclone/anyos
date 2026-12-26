#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-com-single-use.sh PE32.exe PE32+.exe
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
kernel32 GetLastError@0 ExitProcess@4 GetModuleFileNameW@12 GetCommandLineW@0 CreateEventW@16 SetEvent@4 ResetEvent@4 CreateSemaphoreW@16 ReleaseSemaphore@12 WaitForSingleObject@8
advapi32 RegCreateKeyExW@36 RegSetValueExW@24 RegCloseKey@4
ole32 CoInitializeEx@8 CoUninitialize@0 CoRegisterClassObject@20 CoRevokeClassObject@4 CoGetClassObject@20
L
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_com_single_use.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$4" \
        "$work/test.obj" "${libs[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
