#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-winspool64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32.dll ExitProcess GetLastError SetLastError LoadLibraryW GetProcAddress
library winspool.drv OpenPrinterW ClosePrinter GetPrinterW EnumPrintersW DeviceCapabilitiesW DocumentPropertiesW \
    IsValidDevmodeW StartDocPrinterW XcvDataW AddPrinterW DeletePrinter DeletePrinterDriverExW
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_winspool.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" \
    "$work/kernel32.dll.lib" "$work/winspool.drv.lib"
