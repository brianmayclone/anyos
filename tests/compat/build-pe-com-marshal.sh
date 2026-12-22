#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 CreateThread@24 WaitForSingleObject@8 GetExitCodeThread@8 CloseHandle@4 >"$work/kernel32.def"
cat >"$work/ole32.def" <<'DEF'
LIBRARY ole32.dll
EXPORTS
CoInitializeEx@8
CoUninitialize@0
CreateStreamOnHGlobal@12
CoMarshalInterface@24
CoUnmarshalInterface@12
CoReleaseMarshalData@4
CoMarshalInterThreadInterfaceInStream@12
CoGetInterfaceAndReleaseStream@12
DEF
for dll in kernel32 ole32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_com_marshal.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work/kernel32.lib" "$work/ole32.lib"
