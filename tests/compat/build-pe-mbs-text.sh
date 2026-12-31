#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-mbs-text.sh OUT32 OUT64
set -euo pipefail
source=$(dirname "$0")/windows_mbs_text.c
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
names=$(grep -oE '^API\([^)]*\) _\w+' "$source" | grep -oE '_\w+$')
printf '%s\n' "LIBRARY api-ms-win-crt-multibyte-l1-1-0.dll" EXPORTS "$names" >"$tmp/crt.def"
build() { # OUT TARGET MACHINE LIBRARIES EXIT
    printf '%s\n' "LIBRARY kernel32.dll" EXPORTS "$5" >"$tmp/kernel.def"
    llvm-dlltool -k -m "$4" -d "$tmp/kernel.def" -l "$tmp/kernel.lib"
    llvm-dlltool -m "$4" -d "$tmp/crt.def" -l "$tmp/crt.lib"
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -fno-builtin -Wall -Wextra -Werror \
        -c "$source" -o "$tmp/test.obj"
    lld-link /machine:"$3" /nodefaultlib /subsystem:console /entry:start /out:"$1" "$tmp/test.obj" "$tmp"/{kernel,crt}.lib
}
build "$1" i686 x86 i386 ExitProcess@4
build "$2" x86_64 x64 i386:x86-64 ExitProcess
