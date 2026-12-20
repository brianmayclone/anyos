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
void mainCRTStartup(void) { ExitProcess(test_bcrypt()); }
EOF
exports=(BCryptOpenAlgorithmProvider@16 BCryptCloseAlgorithmProvider@8 BCryptCreateHash@28
         BCryptHashData@16 BCryptFinishHash@16 BCryptDestroyHash@4 BCryptGetProperty@24 BCryptGenRandom@16)
for bits in 32 64; do
    if [[ $bits == 32 ]]; then
        arch=i386; target=i686; machine=x86; exit=ExitProcess@4
    else
        arch=i386:x86-64; target=x86_64; machine=x64; exit=ExitProcess
        exports=("${exports[@]%@*}")
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "$exit" > "$tmp/kernel32.def"
    printf '%s\n' 'LIBRARY bcrypt.dll' EXPORTS "${exports[@]}" > "$tmp/bcrypt.def"
    for dll in kernel32 bcrypt; do
        llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -ffreestanding -fno-stack-protector -O2 \
        -Wall -Wextra -Werror -I"$(dirname "$0")" -c "$tmp/main.c" -o "$tmp/probe.obj"
    lld-link "/machine:$machine" "/out:$out/bcrypt$bits.exe" /nodefaultlib /subsystem:console \
        /entry:mainCRTStartup "$tmp/probe.obj" "$tmp/kernel32.lib" "$tmp/bcrypt.lib"
done
