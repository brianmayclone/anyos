#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess GetLastError >"$work/kernel32.def"
printf '%s\n' 'LIBRARY propsys.dll' EXPORTS VariantToString >"$work/propsys.def"
printf '%s\n' 'LIBRARY wevtapi.dll' EXPORTS EvtCreateRenderContext EvtClose EvtQuery >"$work/wevtapi.def"
printf '%s\n' 'LIBRARY cryptui.dll' EXPORTS CryptUIDlgSelectCertificateFromStore >"$work/cryptui.def"
for dll in kernel32 propsys wevtapi cryptui; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_property.c" -o "$work/property.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/property.obj" "$work/"*.lib
