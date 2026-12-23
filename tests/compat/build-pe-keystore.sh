#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-keystore.sh OUT32 OUT64. The key and its signatures are new in every build.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
openssl genrsa -out "$tmp/key.pem" 2048 2>/dev/null
printf 'anyOS key storage test' >"$tmp/text"
openssl dgst -sha256 -binary "$tmp/text" >"$tmp/hash"
openssl dgst -sha256 -sign "$tmp/key.pem" -out "$tmp/pkcs1" "$tmp/text"
openssl dgst -sha256 -sign "$tmp/key.pem" -sigopt rsa_padding_mode:pss -sigopt rsa_pss_saltlen:32 -out "$tmp/pss" "$tmp/text"
modulus=$(openssl rsa -in "$tmp/key.pem" -noout -modulus | sed 's/.*=//')
python3 - "$tmp" "$modulus" >"$tmp/vector.h" <<'PY'
import struct, sys
from pathlib import Path
base, modulus = Path(sys.argv[1]), bytes.fromhex(sys.argv[2])
parts = {'key': struct.pack('<6I', 0x31415352, 2048, 3, len(modulus), 0, 0) + b'\1\0\1' + modulus}
parts.update((name, (base / name).read_bytes()) for name in ('hash', 'pkcs1', 'pss'))
for name, data in parts.items():
    print('static const unsigned char %s[] = {%s};' % (name, ','.join(map(str, data))))
PY
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY ncrypt.dll' EXPORTS NCryptEnumStorageProviders@12 NCryptOpenStorageProvider@12 NCryptImportKey@32 \
    NCryptExportKey@32 NCryptGetProperty@24 NCryptSetProperty@20 NCryptVerifySignature@28 NCryptSignHash@32 \
    NCryptOpenKey@20 NCryptFreeObject@4 NCryptFreeBuffer@4 >"$tmp/keys.def"
printf '%s\n' 'LIBRARY bcrypt.dll' EXPORTS BCryptOpenAlgorithmProvider@16 BCryptCloseAlgorithmProvider@8 >"$tmp/prim.def"
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for dll in kernel keys prim; do llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        "-I$tmp" -c "$(dirname "$0")/windows_keystore.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$output" "$tmp/test.obj" "$tmp/kernel.lib" "$tmp/keys.lib" "$tmp/prim.lib"
done
