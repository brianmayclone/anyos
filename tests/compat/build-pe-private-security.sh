#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-private-security.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4 dll
    declare -A names=(
        [kernel32]="ExitProcess@4 GetLastError@0 GetCurrentProcess@0 CloseHandle@4"
        [advapi32]="CreatePrivateObjectSecurityWithMultipleInheritance@36 SetPrivateObjectSecurityEx@24 DestroyPrivateObjectSecurity@4 CreatePrivateObjectSecurity@24 SetPrivateObjectSecurity@20 GetPrivateObjectSecurity@20 OpenProcessToken@12 IsValidSecurityDescriptor@4"
        [ntdll]="RtlNumberOfSetBits@4 RtlFindNextForwardRunClear@12"
    )
    for dll in "${!names[@]}"; do
        local list=(${names[$dll]})
        [[ $machine == x64 ]] && list=("${list[@]%@*}")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_private_security.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work"/{kernel32,advapi32,ntdll}.lib
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
