#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess >"$work/kernel32.def"
printf '%s\n' 'LIBRARY msi.dll' EXPORTS MsiProvideComponentW MsiProvideComponentFromDescriptorW \
    MsiProvideQualifiedComponentW MsiProvideQualifiedComponentA MsiProvideQualifiedComponentExW MsiGetComponentPathW >"$work/msi.def"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS RegCreateKeyExW RegSetValueExW RegDeleteKeyW RegCloseKey >"$work/advapi32.def"
for dll in kernel32 msi advapi32; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_msi_descriptor.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/test.obj" "$work/kernel32.lib" "$work/msi.lib" "$work/advapi32.lib"
