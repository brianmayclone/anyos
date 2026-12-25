#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-nt-file-offset.sh PE32.exe PE32+.exe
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
kernel32 ExitProcess@4 GetLastError@0 GetTempPathW@8 GetTempFileNameW@16 CreateFileW@28 ReadFile@20 WriteFile@20 GetOverlappedResult@16 SetFilePointer@16 LockFile@20 UnlockFile@20 LockFileEx@24 UnlockFileEx@20 CloseHandle@4 CreateThread@24 WaitForSingleObject@8 GetExitCodeThread@8 CreateEventW@16
ntdll NtWriteFile@36 NtReadFile@36
L
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_nt_file_offset.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$4" \
        "$work/test.obj" "${libs[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
