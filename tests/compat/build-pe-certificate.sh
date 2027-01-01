#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-certificate.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS LocalFree@4 ExitProcess@4 GetLastError@0 >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY CRYPT32.dll' EXPORTS CertOpenStore@20 CertCloseStore@8 CertDeleteCertificateFromStore@4 CertEnumCertificatesInStore@8 \
    CertFreeCertificateContext@4 CryptQueryObject@44 CertGetCertificateContextProperty@16 CertGetNameStringW@24 CertGetNameStringA@24 \
    CertVerifyTimeValidity@8 CryptFindOIDInfo@12 CryptDecodeObject@28 CryptDecodeObjectEx@32 CertGetIssuerCertificateFromStore@16 \
    CertFindCertificateInStore@24 CertAddCertificateLinkToStore@16 CertStrToNameW@28 CertStrToNameA@28 CertNameToStrW@20 CryptFormatObject@36 \
    CertFindExtension@12 CertGetEnhancedKeyUsage@16 CertGetIntendedKeyUsage@16 >"$tmp/crypt.def"
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for dll in kernel crypt; do llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_certificate.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$output" "$tmp/test.obj" "$tmp/kernel.lib" "$tmp/crypt.lib"
done
