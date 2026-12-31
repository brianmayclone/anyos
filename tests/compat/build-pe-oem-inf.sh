#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-oem-inf.sh OUT32 OUT64
set -euo pipefail
source=$(dirname "$0")/windows_oem_inf.c
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
build() { # OUT TARGET MACHINE LIBRARIES
    local out=$1 target=$2 machine=$3 libraries=$4
    library() {
        local names=("${@:2}")
        [[ $machine == x64 ]] && names=("${names[@]%@*}")
        printf '%s\n' "LIBRARY $1.dll" EXPORTS "${names[@]}" >"$tmp/$1.def"
        llvm-dlltool -k -m "$libraries" -d "$tmp/$1.def" -l "$tmp/$1.lib"
    }
    library kernel32 CreateFileW@28 WriteFile@20 CloseHandle@4 DeleteFileW@4 GetFileAttributesW@4 GetLastError@0 ExitProcess@4
    library setupapi SetupCopyOEMInfW@32 SetupUninstallOEMInfW@12 SetupUninstallOEMInfA@12 InstallHinfSectionW@16
    library advapi32 RegGetValueW@28 RegDeleteKeyW@8 OpenSCManagerW@12 OpenServiceW@12 QueryServiceConfigW@16 \
        QueryServiceStatusEx@20 StartServiceW@12 CloseServiceHandle@4
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$source" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /out:"$out" "$tmp"/{test.obj,kernel32.lib,setupapi.lib,advapi32.lib}
}
build "$1" i686 x86 i386
build "$2" x86_64 x64 i386:x86-64
