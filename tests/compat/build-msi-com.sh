#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Create a test MSI plus a PE64 client. Place the MSI at C:\multi.msi.
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
out=${1:?usage: build-msi-com.sh OUT.msi OUT.exe}
exe=${2:?missing test client path}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(
    cd "$work"
    printf 'core\n' >hello.txt
    printf 'optional\n' >second.txt
    printf 'shared\n' >shared.txt
    wixl -o multi.msi "$src/windows_msi_features.wxs"
    clsid='{6F44CA92-F202-41A1-B406-D4EA740815DC}'
    appid='{65100C51-4A4D-47DD-B4FC-8D2560F4E36D}'
    other='{4AFDB780-0B71-4F60-975D-144892B02E58}'
    printf 'CLSID\tContext\tComponent_\tProgId_Default\tDescription\tAppId_\tFileTypeMask\tIcon_\tIconIndex\tDefInprocHandler\tArgument\tFeature_\tAttributes\r\n' >Class.idt
    printf 's38\ts32\ts72\tS255\tL255\tS38\tS255\tS72\tI2\tS32\tS255\ts38\tI2\r\nClass\tCLSID\tContext\tComponent_\r\n' >>Class.idt
    printf '%s\tLocalServer32\tExample\tAnyMsi.Probe.1\tProbe\t%s\t\t\t\t\t\tMain\t\r\n' "$clsid" "$appid" >>Class.idt
    printf '%s\tInprocServer32\tOptional\t\tOther\t\t\t\t\t\t\tExtra\t\r\n' "$other" >>Class.idt
    printf 'AppId\tRemoteServerName\tLocalService\tServiceParameters\tDllSurrogate\tActivateAtStorage\tRunAsInteractiveUser\r\n' >AppId.idt
    printf 's38\tS255\tS255\tS255\tS255\tI2\tI2\r\nAppId\tAppId\r\n%s\t\t\t\t\t\t\r\n' "$appid" >>AppId.idt
    printf 'ProgId\tProgId_Parent\tClass_\tDescription\tIcon_\tIconIndex\r\ns255\tS255\tS38\tL255\tS72\tI2\r\nProgId\tProgId\r\n' >ProgId.idt
    printf 'AnyMsi.Probe.1\t\t%s\tProbe\t\t\r\nAnyMsi.Probe\tAnyMsi.Probe.1\t\tProbe\t\t\r\n' "$clsid" >>ProgId.idt
    msiinfo export multi.msi InstallExecuteSequence >InstallExecuteSequence.idt
    printf 'UnregisterClassInfo\t\t2700\r\nUnregisterProgIdInfo\t\t2900\r\nRegisterClassInfo\t\t4600\r\nRegisterProgIdInfo\t\t4800\r\n' >>InstallExecuteSequence.idt
    msibuild multi.msi -i AppId.idt -i Class.idt -i ProgId.idt -i InstallExecuteSequence.idt
)
cp "$work/multi.msi" "$out"
bash "$src/build-pe-msi-database.sh" "$exe" --com
