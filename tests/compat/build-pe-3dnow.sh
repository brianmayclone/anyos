#!/bin/sh
# SPDX-License-Identifier: MIT
# Build now32.exe and now64.exe.
set -eu
src=$(dirname "$0")
out=$1
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    bits=$1 machine=$2 target=$3; shift 3
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "$@" >"$work/$bits.def"
    llvm-dlltool -m "$machine" -k -d "$work/$bits.def" -l "$work/$bits.lib"
    clang --target="$target" -O1 -msse2 -ffreestanding -fno-stack-protector -fno-builtin \
        -Wall -Wextra -Werror -c "$src/windows_3dnow.c" -o "$work/$bits.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out/now$bits.exe" \
        "$work/$bits.obj" "$work/$bits.lib"
}
build 32 i386 i686-pc-windows-msvc ExitProcess@4 GetTickCount@0 IsProcessorFeaturePresent@4 WriteFile@20 GetStdHandle@4
build 64 i386:x86-64 x86_64-pc-windows-msvc ExitProcess GetTickCount IsProcessorFeaturePresent WriteFile GetStdHandle
