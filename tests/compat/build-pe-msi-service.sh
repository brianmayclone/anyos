#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$1"
for bits in 32 64; do
    target=i686; machine=i386; arch=x86
    if [[ $bits == 64 ]]; then target=x86_64; machine=i386:x86-64; arch=x64; fi
    make_import() {
        local dll=$1
        shift
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$tmp/$dll.def"
        if [[ $bits == 64 ]]; then sed -i 's/@[0-9]*$//' "$tmp/$dll.def"; fi
        llvm-dlltool -m "$machine" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    }
    make_import kernel32 GetLastError@0 GetFileAttributesW@4 ExitProcess@4 Sleep@4
    make_import advapi32 OpenSCManagerW@12 OpenServiceW@12 CloseServiceHandle@4 \
        QueryServiceConfigW@16 QueryServiceStatus@8 StartServiceW@12
    clang --target="$target"-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_msi_service.c" -o "$tmp/build.obj"
    lld-link /machine:"$arch" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$1/scmsi$bits.exe" "$tmp/build.obj" "$tmp"/*.lib
done
