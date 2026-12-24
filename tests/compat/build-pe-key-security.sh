#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-key-security.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
k=(ExitProcess@4 LocalFree@4)
a=(RegCreateKeyExW@36 RegOpenKeyExW@20 RegCloseKey@4 RegSetValueExW@24 RegQueryInfoKeyW@48 RegDeleteKeyW@8
    RegGetKeySecurity@16 RegSetKeySecurity@12 GetSecurityInfo@32 GetNamedSecurityInfoW@32 SetNamedSecurityInfoW@28
    InitializeAcl@12 AddAccessAllowedAceEx@20 InitializeSecurityDescriptor@8 SetSecurityDescriptorDacl@16
    IsValidSecurityDescriptor@4)
library() { # machine arch dll names...
    local machine=$1 arch=$2 dll=$3
    shift 3
    local list=("$@")
    [[ $machine == x64 ]] && list=("${list[@]%@*}")
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
    llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
build() { # machine target arch out
    library "$1" "$3" kernel32 "${k[@]}"
    library "$1" "$3" advapi32 "${a[@]}"
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_key_security.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$4" \
        "$work"/{test.obj,kernel32.lib,advapi32.lib}
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
