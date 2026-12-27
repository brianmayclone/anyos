#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-signature-settings.sh PE32.exe PE32+.exe
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 GetModuleFileNameW@12 CopyFileW@12 DeleteFileW@4 CreateFileW@28 \
    SetFilePointer@16 ReadFile@20 WriteFile@20 CloseHandle@4 >"$tmp/kernel32.def"
printf '%s\n' 'LIBRARY WINTRUST.dll' EXPORTS WinVerifyTrust@12 WTHelperProvDataFromStateData@4 \
    WTHelperGetProvSignerFromChain@16 WTHelperGetProvCertFromChain@8 >"$tmp/wintrust.def"
printf '%s\n' 'LIBRARY CRYPT32.dll' EXPORTS CryptQueryObject@44 CertEnumCertificatesInStore@8 CertCloseStore@8 \
    CertGetCertificateChain@32 CertFreeCertificateChain@4 CertVerifyCertificateChainPolicy@16 >"$tmp/crypt32.def"
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for dll in kernel32 wintrust crypt32; do llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_signature_settings.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$output" "$tmp/test.obj" \
        "$tmp"/{kernel32,wintrust,crypt32}.lib
done
