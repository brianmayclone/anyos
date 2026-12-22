#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
mkdir -p "${1:?output directory}"
out=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
# Copy cost32.exe and cost32.msi to C:\game in a fresh guest. Expect exit 0.
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 OutputDebugStringA@4 \
    SetEnvironmentVariableW@8 GetEnvironmentVariableW@12 > kernel32.def
printf '%s\n' 'LIBRARY msi.dll' EXPORTS 'MsiGetMode@8 @64 NONAME' 'MsiGetPropertyW@16 @74 NONAME' \
    'MsiGetTargetPathW@16 @80 NONAME' 'MsiInstallProductW@8 @88 NONAME' > msi.def
for lib in kernel32 msi; do
    llvm-dlltool -m i386 -k -d "$lib.def" -l "$lib.lib"
done
flags=(--target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror)
clang "${flags[@]}" -c "$src/windows_msi_cost_prefix.c" -o main.obj
clang "${flags[@]}" -DACTION_DLL -c "$src/windows_msi_cost_prefix.c" -o actions.obj
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out/cost32.exe" main.obj kernel32.lib msi.lib
lld-link /machine:x86 /nodefaultlib /dll /noentry /out:actions.dll \
    '/export:Begin=_Begin@4' '/export:Mode=_Mode@4' '/export:Finish=_Finish@4' actions.obj kernel32.lib msi.lib
printf 'first\n' >hello.txt
printf 'second\n' >second.txt
sed -e 's/3BDB6920-8A74-46C9-BDE8-AB876113ADB1/46DD276E-3537-4E1E-90D6-A47A6315F73E/' \
    -e 's/anyOS MSI Demo/anyOS MSI Cost Probe/' -e 's/Name="MsiDemo"/Name="MsiCostProbe"/' \
    -e '/<Media /a\
    <Binary Id="CostActions" SourceFile="actions.dll"/>
' "$src/windows_msi_payload.wxs" >cost32.wxs
wixl -o cost32.msi cost32.wxs
msiinfo export cost32.msi InstallExecuteSequence >InstallExecuteSequence.idt
printf 'BeginProbe\t\t1\r\nSetARPINSTALLLOCATION\tNot Installed\t1010\r\nModeProbe\t\t4001\r\nFinishProbe\t\t-1\r\n' >>InstallExecuteSequence.idt
printf 'Action\tType\tSource\tTarget\tExtendedType\r\ns72\ti2\tS72\tS255\tI4\r\nCustomAction\tAction\r\n' >CustomAction.idt
printf 'BeginProbe\t1\tCostActions\tBegin\t\r\nSetARPINSTALLLOCATION\t51\tARPINSTALLLOCATION\t[INSTALLDIR]\t\r\nModeProbe\t3073\tCostActions\tMode\t\r\nFinishProbe\t1\tCostActions\tFinish\t\r\n' >>CustomAction.idt
msibuild cost32.msi -i CustomAction.idt -i InstallExecuteSequence.idt
cp cost32.msi "$out/"
