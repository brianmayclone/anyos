#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryA@4 GetProcAddress@8 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY msi.dll' EXPORTS 'MsiRemovePatchesW@16 @238 NONAME' 'MsiOpenPackageExW@12 @232 NONAME' \
    'MsiSourceListClearAllW@12 @209 NONAME' 'MsiSourceListGetInfoW@28 @266 NONAME' \
    'MsiLocateComponentA@12 @89 NONAME' >"$work/msi.def"
for dll in kernel32 msi; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fshort-wchar -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_msi_ordinals32.c" -o "$work/probe.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
    "$work/probe.obj" "$work/kernel32.lib" "$work/msi.lib"
