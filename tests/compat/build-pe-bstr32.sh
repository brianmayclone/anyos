#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS LoadLibraryA@4 GetProcAddress@8 ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY oleaut32.dll' EXPORTS 'SysAllocStringByteLen@8 @150 NONAME' SysStringLen@4 SysStringByteLen@4 SysFreeString@4 VariantCopy@8 >"$work/oleaut32.def"
for dll in kernel32 oleaut32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_bstr32.c" -o "$work/oleaut32.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/oleaut32.obj" "$work/kernel32.lib" "$work/oleaut32.lib"
