#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Run reginst.exe in a disposable guest. Expect exit 0 and no leftover probe key.
set -euo pipefail
mkdir -p "${1:?output directory}"
out=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryA@4 FreeLibrary@4 \
    GetProcAddress@8 GetModuleHandleW@4 GetModuleFileNameW@12 >kernel32.def
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS RegOpenKeyExW@20 RegQueryValueExW@24 \
    RegCloseKey@4 >advapi32.def
for lib in kernel32 advapi32; do
    llvm-dlltool -m i386 -k -d "$lib.def" -l "$lib.lib"
done

# An absent optional list member must not suppress the section after it.
sed 's/$/\r/' >probe.inf <<'INF'
[Version]
Signature="$CHICAGO$"
[Reg]
AddReg=Basic,Optional,Extra
[Unreg]
DelReg=Optional,Cleanup
[Basic]
HKCU,Software\%Probe%,,,"%Title%"
HKCU,Software\%Probe%,"Path",%Expand%,%_MOD_PATH%
[Extra]
HKCU,Software\%Probe%,"Number",0x10001,42
HKCU,Software\%Probe%\Child,"FromCaller",,"%TOKEN%"
[Cleanup]
HKCU,Software\%Probe%
[Strings]
Probe="WXERegInstall32"
Title = "Registry, probe"
Expand = 0x00020000
INF
printf '%s\n' 'REGINST REGINST "probe.inf"' >probe.rc
llvm-rc /fo probe.res probe.rc
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$src/windows_reginstall32.c" -o main.obj
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out/reginst.exe" main.obj probe.res kernel32.lib advapi32.lib
