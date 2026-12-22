#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:?expected output EXE path}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess GetLocaleInfoW GetDateFormatW GetTimeFormatW GetDateFormatEx >"$work/kernel32.def"
{
    printf '%s\n' 'LIBRARY oleaut32.dll' EXPORTS
    while read -r ordinal name; do echo "$name @$ordinal NONAME"; done <<'LIST'
2 SysAllocString
6 SysFreeString
7 SysStringLen
9 VariantClear
10 VariantCopy
11 VariantCopyInd
12 VariantChangeType
15 SafeArrayCreate
16 SafeArrayDestroy
18 SafeArrayGetElemsize
22 SafeArrayUnlock
23 SafeArrayAccessData
24 SafeArrayUnaccessData
25 SafeArrayGetElement
26 SafeArrayPutElement
27 SafeArrayCopy
37 SafeArrayAllocData
39 SafeArrayDestroyData
40 SafeArrayRedim
77 SafeArrayGetVartype
84 VarR8FromStr
94 VarDateFromStr
111 VarBstrFromR4
112 VarBstrFromR8
114 VarBstrFromDate
125 VarBoolFromStr
147 VariantChangeTypeEx
148 SafeArrayPtrOfIndex
161 LoadTypeLib
176 VarCmp
184 SystemTimeToVariantTime
185 VariantTimeToSystemTime
202 CreateErrorInfo
313 VarBstrCat
314 VarBstrCmp
411 SafeArrayCreateVector
LIST
} >"$work/oleaut32.def"
for dll in kernel32 oleaut32; do
    lld-link /lib /machine:x64 "/def:$work/$dll.def" "/out:$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fshort-wchar -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_oleaut64.c" -o "$work/probe.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$out" \
    "$work/probe.obj" "$work/kernel32.lib" "$work/oleaut32.lib"
