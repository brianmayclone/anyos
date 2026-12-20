#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 GetLastError@0 >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY CRYPT32.dll' EXPORTS CertOpenStore@20 CertCloseStore@8 \
    CertCreateCertificateContext@12 CertAddEncodedCertificateToStore@24 CertAddCertificateContextToStore@16 \
    CertEnumCertificatesInStore@8 CertDuplicateCertificateContext@4 CertFreeCertificateContext@4 >"$tmp/crypt.def"
for target in i686 x86_64; do
    arch=i386
    output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64
        output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for dll in kernel crypt; do
        llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_root_store.c" -o "$tmp/root.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$output" \
        "$tmp/root.obj" "$tmp/kernel.lib" "$tmp/crypt.lib"
done
