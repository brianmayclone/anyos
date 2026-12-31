#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-crt-typeinfo32.sh OUTPUT.exe type3040.dll
set -euo pipefail
out=${1:?expected a PE32 output path}
dll=${2:?expected the companion DLL output path}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryA@4 FreeLibrary@4 GetProcAddress@8 >"$work/k.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
printf '%s\n' 'LIBRARY VCRUNTIME140.dll' EXPORTS __std_type_info_name __std_type_info_hash \
    __std_type_info_compare __std_type_info_destroy_list __std_exception_copy __std_exception_destroy >"$work/v.def"
llvm-dlltool -m i386 -d "$work/v.def" -l "$work/v.lib"
for mode in PROBE PLUGIN; do
    clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin \
        -Wall -Wextra -Werror -D"$mode" -c "$(dirname "$0")/windows_crt_typeinfo32.c" -o "$work/$mode.obj"
done
lld-link /machine:x86 /nodefaultlib /timestamp:0 /dll /entry:DllMain@12 /export:Report=_Report@4 \
    /implib:"$work/plugin.lib" /out:"$dll" "$work/PLUGIN.obj" "$work/v.lib"
lld-link /machine:x86 /nodefaultlib /timestamp:0 /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/PROBE.obj" "$work/k.lib" "$work/v.lib"
