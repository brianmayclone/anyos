#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tls=()
if (( $# > 2 )); then
    # Extra arguments are an ASCII DNS name, DER leaf, then DER issuers.
    # No private keys, signed applications or stored network responses.
    python3 - "${@:3}" >"$tmp/tls_inputs.h" <<'PYTLS'
import re, sys
from pathlib import Path
assert re.fullmatch(r"[a-zA-Z0-9.-]{1,253}", sys.argv[1])
assert 4 <= len(sys.argv) <= 18
print('static const unsigned short server_name[] = L"' + sys.argv[1] + '";')
for i, path in enumerate(sys.argv[2:]):
    data = Path(path).read_bytes()
    assert 0 < len(data) <= 65536
    print('static const unsigned char der%d[] = {' % i, ','.join(map(str, data)), '};')
print('static const struct { const unsigned char *data; unsigned size; } certs[] = {')
for i in range(len(sys.argv)-2):
    print('{der%d, sizeof der%d},' % (i, i))
print('};')
PYTLS
    tls=(-DWXE_TEST_TLS "-I$tmp")
    if [[ ${WXE_CHECK_CRL:-0} == 1 ]]; then tls+=(-DWXE_TEST_CRL); fi
fi
printf '%s\n' 'LIBRARY KERNEL32.dll'  EXPORTS ExitProcess@4 GetLastError@0 >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY CRYPT32.dll' EXPORTS CertOpenStore@20 CertCloseStore@8 \
    CertGetCertificateChain@32 CertFreeCertificateChain@4 CertVerifyCertificateChainPolicy@16 \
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
    clang "${tls[@]}" --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_root_store.c" -o "$tmp/root.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$output" \
        "$tmp/root.obj" "$tmp/kernel.lib" "$tmp/crypt.lib"
done
