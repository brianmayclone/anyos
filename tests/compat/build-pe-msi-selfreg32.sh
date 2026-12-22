#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Copy to C:\game in a fresh guest. Run fail32.exe first, then self32.exe.
# Both should exit 0. The successful installation remains in this guest.
# Optional second argument --readonly creates a compressed read-only File row.
set -euo pipefail
flags=()
case "${2-}" in
    "") ;;
    --readonly) flags=(-DEXPECT_READONLY) ;;
    *) echo "usage: $0 OUT [--readonly]" >&2; exit 2 ;;
esac
mkdir -p "${1:?output directory}"
out=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 OutputDebugStringA@4 \
    SetEnvironmentVariableW@8 GetEnvironmentVariableW@12 GetFileAttributesW@4 >kernel32.def
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS RegOpenKeyExW@20 RegQueryValueExW@24 \
    RegCloseKey@4 >advapi32.def
printf '%s\n' 'LIBRARY msi.dll' EXPORTS 'MsiInstallProductW@8 @88 NONAME' >msi.def
for lib in kernel32 advapi32 msi; do
    llvm-dlltool -m i386 -k -d "$lib.def" -l "$lib.lib"
done
compile() {
    clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror "${flags[@]}" -c "$src/windows_msi_selfreg32.c" "$@"
}
compile -DPAYLOAD -o probe.obj
lld-link /machine:x86 /nodefaultlib /dll /noentry /out:probe.dll \
    '/export:DllRegisterServer=_DllRegisterServer@0' \
    '/export:DllUnregisterServer=_DllUnregisterServer@0' probe.obj kernel32.lib advapi32.lib
compile -DEXPECT_FAILURE -o fail32.obj
compile -o self32.obj
for name in fail32 self32; do
    lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out/$name.exe" "$name.obj" kernel32.lib advapi32.lib msi.lib
done
cat >self32.wxs <<'XML'
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Product Id="D241D25E-9E9B-4A66-B3A4-4444AB995AF7" Name="anyOS MSI SelfReg Probe"
           Language="1033" Version="1.0.0" Manufacturer="anyOS"
           UpgradeCode="EEA3869F-53AA-46EE-804F-6E20B817E7D2">
    <Package InstallerVersion="200" Compressed="yes"/>
    <Media Id="1" Cabinet="selfreg.cab" EmbedCab="yes"/>
    <Directory Id="TARGETDIR" Name="SourceDir">
      <Directory Id="ProgramFilesFolder">
        <Directory Id="INSTALLDIR" Name="MsiSelfReg">
          <Component Id="Example" Guid="16AB56D2-D38F-45B5-B091-D3D72DB9C215">
            <File Id="Probe" Source="probe.dll" KeyPath="yes"/>
            <RegistryValue Root="HKCU" Key="Software\anyOSSelfRegProbe" Name="Ready" Type="integer" Value="42"/>
          </Component>
        </Directory>
      </Directory>
    </Directory>
    <Feature Id="Main" Title="Demo" Level="1"><ComponentRef Id="Example"/></Feature>
  </Product>
</Wix>
XML
wixl -o self32.msi self32.wxs
msiinfo export self32.msi InstallExecuteSequence >InstallExecuteSequence.idt
printf 'SelfUnregModules\t\t2200\r\nSelfRegModules\t\t5600\r\n' >>InstallExecuteSequence.idt
printf 'File_\tCost\r\ns72\tI2\r\nSelfReg\tFile_\r\nProbe\t1\r\n' >SelfReg.idt
msibuild self32.msi -i SelfReg.idt -i InstallExecuteSequence.idt
if [[ ${2-} == --readonly ]]; then
    msibuild self32.msi -q "UPDATE \`File\` SET \`Attributes\` = 16385 WHERE \`File\` = 'Probe'"
    msiinfo export self32.msi File | awk -F '\t' '$1=="Probe" && $7==16385 { found++ } END { exit found != 1 }'
fi
cp self32.msi "$out/"
