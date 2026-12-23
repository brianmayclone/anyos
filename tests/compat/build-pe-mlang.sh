#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-mlang.sh PE32+.exe
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$1.def" -l "$work/$1.lib"
}
imports kernel32 ExitProcess GetLastError IsValidCodePage MultiByteToWideChar WideCharToMultiByte
imports ole32 CoInitializeEx CoCreateInstance CreateStreamOnHGlobal
imports oleaut32 SysFreeString
imports xmllite CreateXmlReader
imports mlang Rfc1766ToLcidA LcidToRfc1766A ConvertINetString
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -Wall -Wextra -Werror -c "$here/windows_mlang.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work"/{kernel32,ole32,oleaut32,xmllite,mlang}.lib
