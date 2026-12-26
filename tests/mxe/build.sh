#!/bin/sh
# Builds the macOS test programs with Clang and ld64.lld, without an SDK.
# Usage: build.sh OUTPUT_DIRECTORY
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$1
mkdir -p "$out"
flags="-target x86_64-apple-macos11 -O1 -Wall -Werror -Wno-incompatible-library-redeclaration -ffreestanding"
for name in abi access; do clang $flags -c "$here/$name.c" -o "$out/$name.o"; done
# A stub library lists what the programs import. The loader checks at run
# time whether MXE has it.
{
  printf -- '--- !tapi-tbd\ntbd-version: 4\ntargets: [ x86_64-macos ]\n'
  printf "install-name: '/usr/lib/libSystem.B.dylib'\nexports:\n  - targets: [ x86_64-macos ]\n    symbols: [ "
  for name in abi access; do llvm-nm -u -j "$out/$name.o"; done | sort -u | sed "s/.*/'&',/" | tr '\n' ' '
  printf 'dyld_stub_binder ]\n...\n'
} > "$out/libSystem.tbd"
link() { ld64.lld -arch x86_64 -platform_version macos 11.0 11.0 "$@"; }
link -fixup_chains "$out/abi.o" "$out/libSystem.tbd" -o "$out/abi-chained"
link -no_fixup_chains "$out/abi.o" "$out/libSystem.tbd" -o "$out/abi-opcodes"
# At a fixed address, like some large programs for Intel processors.
link -no_pie -no_fixup_chains "$out/abi.o" "$out/libSystem.tbd" -o "$out/abi-fixed"
link -fixup_chains "$out/access.o" "$out/libSystem.tbd" -o "$out/access"
