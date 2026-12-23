#!/bin/sh
# Builds the macOS test programs with Clang and ld64.lld, without an SDK.
# Usage: build.sh OUTPUT_DIRECTORY
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$1
mkdir -p "$out"
flags="-target x86_64-apple-macos11 -O1 -Wall -Werror -Wno-incompatible-library-redeclaration -ffreestanding"
clang $flags -c "$here/abi.c" -o "$out/abi.o"
# A stub library lists what the program imports. The loader checks at run
# time whether MXE has it.
{
  printf -- '--- !tapi-tbd\ntbd-version: 4\ntargets: [ x86_64-macos ]\n'
  printf "install-name: '/usr/lib/libSystem.B.dylib'\nexports:\n  - targets: [ x86_64-macos ]\n    symbols: [ "
  llvm-nm -u -j "$out/abi.o" | sed "s/.*/'&',/" | tr '\n' ' '
  printf 'dyld_stub_binder ]\n...\n'
} > "$out/libSystem.tbd"
link() { ld64.lld -arch x86_64 -platform_version macos 11.0 11.0 "$@"; }
link -fixup_chains "$out/abi.o" "$out/libSystem.tbd" -o "$out/abi-chained"
link -no_fixup_chains "$out/abi.o" "$out/libSystem.tbd" -o "$out/abi-opcodes"
