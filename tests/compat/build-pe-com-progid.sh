#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY ole32.dll' EXPORTS CLSIDFromProgID@8 ProgIDFromCLSID@8 CoTaskMemFree@4 >"$work/ole32.def"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS RegCreateKeyExW@36 RegSetValueExW@24 RegDeleteKeyW@8 RegCloseKey@4 >"$work/advapi32.def"
for dll in kernel32 ole32 advapi32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_com_progid.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work/kernel32.lib" "$work/ole32.lib" "$work/advapi32.lib"
