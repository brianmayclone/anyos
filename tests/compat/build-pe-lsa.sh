#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-lsa.sh OUT32 OUT64
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel=(ExitProcess@4 GetLastError@0 GetCurrentProcessId@0 OpenProcess@12 CloseHandle@4)
advapi=(OpenProcessToken@12 GetTokenInformation@20 GetKernelObjectSecurity@20 IsValidSecurityDescriptor@4 LsaOpenPolicy@16
    LsaClose@4 LsaFreeMemory@4 LsaNtStatusToWinError@4 LsaLookupSids@20 LsaLookupNames2@24)
build() { # machine triple linker out
    local dll names
    for dll in kernel32 advapi32; do
        names=("${kernel[@]}")
        [ $dll = advapi32 ] && names=("${advapi[@]}")
        [ "$3" = x64 ] && names=("${names[@]%@*}")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${names[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$1" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$2" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_lsa.c" -o "$work/test.obj"
    lld-link /machine:"$3" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$4" "$work"/{test.obj,kernel32.lib,advapi32.lib}
}
build i386 i686-pc-windows-msvc x86 "${1:-lsa32.exe}"
build i386:x86-64 x86_64-pc-windows-msvc x64 "${2:-lsa64.exe}"
