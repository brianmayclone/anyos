#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess >"$work/kernel32.def"
printf '%s\n' 'LIBRARY ole32.dll' EXPORTS CoInitializeEx CoUninitialize CoRegisterClassObject CoRevokeClassObject \
    CoGetClassObject CoSuspendClassObjects CoResumeClassObjects CoAddRefServerProcess CoReleaseServerProcess \
    CoCreateInstanceEx >"$work/ole32.def"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS RegCreateKeyExW RegOpenKeyExW RegSetValueExW RegQueryValueExW \
    RegDeleteKeyW RegCloseKey >"$work/advapi32.def"
for dll in kernel32 ole32 advapi32; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_class_objects.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/test.obj" "$work/kernel32.lib" "$work/ole32.lib" "$work/advapi32.lib"
