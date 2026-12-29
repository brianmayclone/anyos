#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-crt-search-exports.sh OUT32 OUT64
set -euo pipefail
out32=${1:?PE32 output}
out64=${2:?PE32+ output}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 cpu=$2 link=$3 out=$4
    shift 4
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "$@" >"$work/k.def"
    llvm-dlltool -m "$machine" -k -d "$work/k.def" -l "$work/k.lib"
    clang --target="$cpu-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_crt_search_exports.c" -o "$work/client.obj"
    lld-link /machine:"$link" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out" "$work/client.obj" "$work/k.lib"
}
build i386 i686 x86 "$out32" LoadLibraryW@4 GetProcAddress@8 GetStdHandle@4 WriteFile@20 ExitProcess@4
build i386:x86-64 x86_64 x64 "$out64" LoadLibraryW GetProcAddress GetStdHandle WriteFile ExitProcess
