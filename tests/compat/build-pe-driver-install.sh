#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-driver-install.sh OUT32 OUT64
set -euo pipefail
source=$(dirname "$0")/windows_driver_install.c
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
    library kernel32 GetLastError@0 GetCommandLineW@0 ExitProcess@4
    library advapi32 RegGetValueW@28
    library newdev DiInstallDriverW@16 DiInstallDriverA@16 UpdateDriverForPlugAndPlayDevicesW@20 \
        UpdateDriverForPlugAndPlayDevicesA@20
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$source" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /out:"$out" "$tmp"/{test.obj,kernel32.lib,advapi32.lib,newdev.lib}
}
build "$1" i686 x86 i386
build "$2" x86_64 x64 i386:x86-64
