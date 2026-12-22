#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=$1
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryA@4 GetProcAddress@8 \
    FreeLibrary@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS RegisterClassExA@4 CreateWindowExA@48 DestroyWindow@4 >"$work/user32.def"
printf '%s\n' 'LIBRARY imm32.dll' EXPORTS ImmGetContext@4 ImmAssociateContext@8 ImmReleaseContext@8 ImmGetOpenStatus@4 ImmGetConversionStatus@12 >"$work/imm32.def"
for dll in kernel32 user32 imm32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_imc32.c" -o "$work/probe.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out/imc32.exe" \
    "$work/probe.obj" "$work/kernel32.lib" "$work/user32.lib" "$work/imm32.lib"
