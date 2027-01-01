#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-directory-object.sh OUT32.exe OUT64.exe
set -euo pipefail
out32=$1 out64=$2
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
    library kernel32 BaseGetNamedObjectDirectory@4 CloseHandle@4 CreateEventW@16 DuplicateHandle@28 \
        ExitProcess@4 GetCurrentProcessId@0 GetHandleInformation@8 ProcessIdToSessionId@8 \
        SetHandleInformation@12 WaitForSingleObject@8 CreateThread@24 GetExitCodeThread@8 \
        GetLastError@0 GetCommandLineW@0 GetModuleFileNameW@12 CreateProcessW@40 OpenProcess@12 \
        SetEvent@4 GetExitCodeProcess@8
    library ntdll NtQueryObject@20 NtClose@4
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$here/windows_directory_object.c" -o "$work/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work/kernel32.lib" "$work/ntdll.lib"
}
build i686 i386 "$out32"
build x86_64 i386:x86-64 "$out64"
