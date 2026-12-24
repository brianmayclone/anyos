#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-msi-parts.sh OUTDIR: parts32.exe and parts64.exe, and the packages
# empty.msi for C:\ and parts.msi with parts.cab for the directory PACKAGE in the
# source. Needs wixl, msiinfo, msibuild.
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
out=$(cd "${1:?usage: build-pe-msi-parts.sh OUTDIR}" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess@4 GetCommandLineW@0 GetModuleFileNameW@12 GetCurrentDirectoryW@8 GetFileAttributesW@4
    DeleteFileW@4 CreateFileW@28 WriteFile@20 ReadFile@20 CloseHandle@4 GetLastError@0 Sleep@4)
advapi32=(RegOpenKeyExW@20 RegQueryValueExW@24 RegCloseKey@4 OpenSCManagerW@12 OpenServiceW@12 StartServiceW@12
    QueryServiceStatus@8 CloseServiceHandle@4 StartServiceCtrlDispatcherW@4 RegisterServiceCtrlHandlerW@8
    SetServiceStatus@8)
msi=(MsiInstallProductW@8 MsiConfigureProductExW@16)
build() { # machine triple linker out
    local dll names
    for dll in kernel32 advapi32 msi; do
        declare -n list=$dll
        names=("${list[@]}")
        [ "$3" = x64 ] && names=("${names[@]%@*}")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${names[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$1" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$2" -Os -ffreestanding -fshort-wchar -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$src/windows_msi_parts.c" -o "$work/test.obj"
    lld-link /machine:"$3" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$4" \
        "$work"/{test.obj,kernel32.lib,advapi32.lib,msi.lib}
}
build i386 i686-pc-windows-msvc x86 "$out/parts32.exe"
build i386:x86-64 x86_64-pc-windows-msvc x64 "$out/parts64.exe"
cd "$work"
cp "$out/parts64.exe" program.exe
# A font without glyphs. Only its name table is read.
python3 - <<'P'
import struct
text = 'Any Msi Demo'.encode('utf-16-be')
name = struct.pack('>9H', 0, 1, 18, 3, 1, 0x409, 4, len(text), 0) + text
open('demo.ttf', 'wb').write(struct.pack('>I4H4s3I', 0x10000, 1, 16, 0, 0, b'name', 0, 28, len(name)) + name)
P
echo other >other.txt
# wixl does not write an external cabinet. Take it from an embedded one.
sed 's/EmbedCab="no"/EmbedCab="yes"/' "$src/windows_msi_parts.wxs" >embedded.wxs
wixl -o embedded.msi embedded.wxs
msiinfo extract embedded.msi parts.cab >parts.cab
wixl -o parts.msi "$src/windows_msi_parts.wxs"
export_table() { msiinfo export "$1" "$2" >"$2.idt"; }
export_table parts.msi InstallExecuteSequence
sed -i '/^\(CreateFolders\|RegisterFonts\|UnregisterFonts\|StopServices\|DeleteServices\|InstallServices\|StartServices\)\t/d' InstallExecuteSequence.idt
{
    printf 'StopServices\tVersionNT\t1900\r\nDeleteServices\tVersionNT\t2000\r\nUnregisterFonts\t\t2500\r\n'
    printf 'RegisterFonts\t\t5300\r\nInstallServices\tVersionNT\t5800\r\nMsiConfigureServices\tVersionNT>=600\t5850\r\n'
    printf 'StartServices\tVersionNT\t5900\r\nRunProgram\tNOT REMOVE\t6599\r\nFailProgram\tFAIL=1\t6598\r\n'
} >>InstallExecuteSequence.idt
printf 'File_\tFontTitle\r\ns72\tS128\r\nFont\tFile_\r\nDemo\t\r\n' >Font.idt
{
    printf 'ServiceInstall\tName\tDisplayName\tServiceType\tStartType\tErrorControl\tLoadOrderGroup\tDependencies\tStartName\tPassword\tArguments\tComponent_\tDescription\r\n'
    printf 's72\ts255\tL255\ti4\ti4\ti4\tS255\tS255\tS255\tS255\tS255\ts72\tL255\r\nServiceInstall\tServiceInstall\r\n'
    printf 'Install\tAnyMsiParts\tInstaller test\t16\t3\t0\t\t\tLocalSystem\t\t\tProgram\tTest service\r\n'
} >ServiceInstall.idt
{
    printf 'ServiceControl\tName\tEvent\tArguments\tWait\tComponent_\r\ns72\tl255\ti2\tS255\tI2\ts72\r\nServiceControl\tServiceControl\r\n'
    printf 'Control\tAnyMsiParts\t160\t\t1\tProgram\r\n'
} >ServiceControl.idt
{
    printf 'MsiServiceConfig\tName\tEvent\tConfigType\tArgument\tComponent_\r\ns72\ts255\ti2\ti4\tS0\ts72\r\nMsiServiceConfig\tMsiServiceConfig\r\n'
    printf 'Sid\tAnyMsiParts\t1\t5\t1\tProgram\r\nRights\tAnyMsiParts\t1\t6\tSeImpersonatePrivilege[~]SeDebugPrivilege\tProgram\r\n'
} >MsiServiceConfig.idt
{
    printf 'Action\tType\tSource\tTarget\tExtendedType\r\ns72\ti2\tS72\tS255\tI4\r\nCustomAction\tAction\r\n'
    printf 'RunProgram\t3170\tINSTALLDIR\t"[#Program]" action\t\r\n' # program, directory, continue
    printf 'FailProgram\t3106\tINSTALLDIR\t"[#Program]" action\t\r\n'
} >CustomAction.idt
msibuild parts.msi -i Font.idt -i ServiceInstall.idt -i ServiceControl.idt -i MsiServiceConfig.idt \
    -i CustomAction.idt -i InstallExecuteSequence.idt
wixl -o empty.msi "$src/windows_msi_empty.wxs"
cp parts.msi parts.cab empty.msi "$out/"
