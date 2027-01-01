#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess GetCommandLineW OutputDebugStringA GetFileAttributesW CreateFileW WriteFile CloseHandle DeleteFileW >"$work/kernel32.def"
printf '%s\n' 'LIBRARY msi.dll' EXPORTS 'MsiCloseHandle @8 NONAME' \
   'MsiDatabaseOpenViewW @32 NONAME' 'MsiDoActionW @34 NONAME' 'MsiOpenDatabaseW @92 NONAME' \
   'MsiRecordGetStringW @118 NONAME' 'MsiViewExecute @159 NONAME' \
   'MsiViewFetch @160 NONAME' 'MsiDatabaseIsTablePersistentW @165 NONAME' >"$work/msi.def"
printf '%s\n' 'MsiCreateRecord @17 NONAME' 'MsiRecordGetFieldCount @115 NONAME' \
    'MsiRecordGetInteger @116 NONAME' 'MsiRecordIsNull @119 NONAME' 'MsiRecordReadStream @120 NONAME' \
    'MsiRecordSetInteger @121 NONAME' 'MsiRecordSetStringA @124 NONAME' \
    'MsiRecordSetStringW @125 NONAME' 'MsiRecordClearData @167 NONAME' >>"$work/msi.def"
printf '%s\n' 'MsiDatabaseGetPrimaryKeysW @26 NONAME' 'MsiGetPropertyA @73 NONAME' 'MsiGetPropertyW @74 NONAME' 'MsiGetComponentStateW @51 NONAME' \
    'MsiOpenPackageW @94 NONAME' 'MsiSetPropertyW @145 NONAME' >>"$work/msi.def"
printf '%s\n' 'MsiFormatRecordW @171 NONAME' 'MsiProcessMessage @103 NONAME' \
    'MsiSetExternalUIW @137 NONAME' >>"$work/msi.def"
printf '%s\n' 'MsiInstallProductW @88 NONAME' 'MsiConfigureProductExW @190 NONAME' >>"$work/msi.def"
printf '%s\n' 'MsiGetProductInfoW @70 NONAME' 'MsiLocateComponentW @90 NONAME' \
    'MsiGetUserInfoW @82 NONAME' 'MsiUseFeatureW @155 NONAME' 'MsiUseFeatureExW @193 NONAME' 'MsiQueryFeatureStateW @111 NONAME' 'MsiQueryProductStateW @113 NONAME' \
    'MsiSetInternalUI @141 NONAME' >>"$work/msi.def"
printf '%s\n' 'MsiApplyPatchW @175 NONAME' 'MsiProvideAssemblyW @226 NONAME' >>"$work/msi.def"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS RegOpenKeyExW RegCreateKeyExW RegSetValueExW RegQueryValueExW RegDeleteValueW RegDeleteKeyW RegCloseKey >"$work/advapi32.def"
for dll in kernel32 msi advapi32; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
out=$1
shift
source=windows_msi_database.c
if [[ ${1:-} == --action ]]; then source=windows_msi_action.c; shift; fi
if [[ ${1:-} == --install ]]; then source=windows_msi_install.c; shift; fi
if [[ ${1:-} == --registry ]]; then source=windows_msi_registry.c; shift; fi
if [[ ${1:-} == --shared ]]; then source=windows_msi_shared.c; shift; fi
if [[ ${1:-} == --com ]]; then source=windows_msi_com.c; shift; fi
if [[ ${1:-} == --features ]]; then source=windows_msi_features.c; shift; fi
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror "$@" -c "$(dirname "$0")/$source" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
    "$work/test.obj" "$work"/*.lib
