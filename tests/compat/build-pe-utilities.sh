#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-utilities.sh OUT64.exe OUT32.exe
set -euo pipefail
out64=$1 out32=$2
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    [[ $machine == i386 ]] || sed -i -E 's/@[0-9]+$//' "$work/$dll.def"
    llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
build() {
    local target=$1 machine=$2 out=$3
    library kernel32 ExitProcess@4 GetCurrentProcessId@0 GetModuleFileNameW@12 GetCommandLineW@0 \
        Sleep@4 CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 TerminateProcess@8 \
        GetTempPathW@8 CreateDirectoryW@8 RemoveDirectoryW@4 GetCurrentDirectoryW@8 SetCurrentDirectoryW@4 \
        CreateFileW@28 WriteFile@20 ReadFile@20 DeleteFileW@4 CloseHandle@4 GetStdHandle@4 OutputDebugStringA@4
    library advapi32 RegCreateKeyExW@36 RegSetValueExW@24 RegCloseKey@4 RegDeleteKeyW@8
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$here/windows_utilities.c" -o "$work/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work/kernel32.lib" "$work/advapi32.lib"
}
build x86_64 i386:x86-64 "$out64"
build i686 i386 "$out32"
