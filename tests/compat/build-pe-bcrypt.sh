#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Standalone CNG probes without the Office media required by build-pe-crypt.sh.
set -euo pipefail
out=${1:-.}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$out"
cat > "$tmp/main.c" <<'EOF'
#include <stdint.h>
#include <stddef.h>
typedef uintptr_t Handle;
typedef uint32_t U;
typedef uint16_t W;
typedef unsigned char Byte;
#define API __declspec(dllimport) __stdcall
API void ExitProcess(U);
#include "windows_bcrypt.h"
#include "windows_ecdsa.h"
#include "windows_rsa.h"
#include "windows_cng_functions.h"
#ifdef _WIN64
#include "windows_cng64.h"
#endif
void mainCRTStartup(void) {
    int status = test_bcrypt();
    if (!status) status = test_ecdsa();
    if (!status) status = test_rsa();
    if (!status) status = test_cng_functions();
#ifdef _WIN64
    if (!status) status = test_cng64();
#endif
    ExitProcess(status);
}
EOF
exports=(BCryptHash@28 BCryptDuplicateHash@20 BCryptDeriveKeyPBKDF2@40
         BCryptOpenAlgorithmProvider@16 BCryptCloseAlgorithmProvider@8 BCryptCreateHash@28
         BCryptEnumContextFunctions@20 BCryptFreeBuffer@4 BCryptHashData@16 BCryptFinishHash@16 BCryptDestroyHash@4 BCryptGetProperty@24 BCryptGenRandom@16)
keys=(BCryptGenerateKeyPair@16 BCryptFinalizeKeyPair@8 BCryptExportKey@28 BCryptImportKeyPair@28
      BCryptSignHash@32 BCryptVerifySignature@28 BCryptDestroyKey@4)
for bits in 32 64; do
    extra=()
    if [[ $bits == 32 ]]; then
        arch=i386; target=i686; machine=x86; exit=ExitProcess@4
    else
        arch=i386:x86-64; target=x86_64; machine=x64; exit=ExitProcess
        exports=("${exports[@]:0:11}")
        exports=("${exports[@]%@*}")
        keys=("${keys[@]%@*}")
        printf '%s\n' 'LIBRARY ncrypt.dll' EXPORTS BCryptGetProperty BCryptGenRandom \
            BCryptSetProperty BCryptGenerateSymmetricKey BCryptDecrypt \
            NCryptOpenKey NCryptGetProperty NCryptDecrypt NCryptSignHash NCryptSecretAgreement NCryptDeriveKey > "$tmp/ncrypt.def"
        llvm-dlltool -m "$arch" -d "$tmp/ncrypt.def" -l "$tmp/ncrypt.lib"
        extra+=("$tmp/ncrypt.lib")
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "$exit" > "$tmp/kernel32.def"
    printf '%s\n' 'LIBRARY bcrypt.dll' EXPORTS "${exports[@]}" "${keys[@]}" > "$tmp/bcrypt.def"
    for dll in kernel32 bcrypt; do
        llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -ffreestanding -fno-stack-protector -O2 \
        -Wall -Wextra -Werror -I"$(dirname "$0")" -c "$tmp/main.c" -o "$tmp/probe.obj"
    lld-link "/machine:$machine" "/out:$out/bcrypt$bits.exe" /nodefaultlib /subsystem:console \
        /entry:mainCRTStartup "$tmp/probe.obj" "$tmp/kernel32.lib" "$tmp/bcrypt.lib" "${extra[@]}"
done
