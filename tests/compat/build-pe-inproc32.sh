#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Place both outputs in C:\game and run inproc32.exe. Expected exit 0.
# Exit 1..19 is REG_SZ, 21..39 is REG_EXPAND_SZ, 90..91 is setup.
set -euo pipefail
mkdir -p "${1:?output directory}"
out=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetModuleHandleW@4 \
    GetProcAddress@8 SetEnvironmentVariableW@8 >kernel32.def
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS RegCreateKeyExW@36 RegSetValueExW@24 \
    RegCloseKey@4 RegDeleteTreeW@8 >advapi32.def
printf '%s\n' 'LIBRARY ole32.dll' EXPORTS CoInitializeEx@8 CoUninitialize@0 \
    CoCreateInstance@20 CoGetClassObject@20 >ole32.def
for lib in kernel32 advapi32 ole32; do
    llvm-dlltool -m i386 -k -d "$lib.def" -l "$lib.lib"
done
flags=(--target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror)
clang "${flags[@]}" -c "$src/windows_inproc32.c" -o main.obj
clang "${flags[@]}" -DSERVER -c "$src/windows_inproc32.c" -o server.obj
lld-link /machine:x86 /nodefaultlib /dll /entry:DllMain@12 /implib:server.lib \
    /export:DllGetClassObject=_DllGetClassObject@12 /export:DllCanUnloadNow=_DllCanUnloadNow@0 \
    /out:"$out/iprobe.dll" server.obj
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out/inproc32.exe" main.obj kernel32.lib advapi32.lib ole32.lib
