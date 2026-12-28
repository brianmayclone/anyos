#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-small-requests.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() { # dll names...
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess GetLastError LocalFree
library advapi32 RegCreateKeyExW RegSetValueExW RegSetValueA RegGetValueW RegDeleteTreeW RegCloseKey \
    GetExplicitEntriesFromAclW LogonUserW EnableTraceEx2
library shell32 'ILCreateFromPathW @190 NONAME' 'ILIsEqual @21 NONAME' 'ILIsParent @23 NONAME' \
    'ILFindChild @24 NONAME' 'SHRestricted @100 NONAME' 'SHGetImageList @727 NONAME'
library shlwapi AssocCreate PathParseIconLocationW
library urlmon CoInternetIsFeatureEnabled CoInternetSetFeatureEnabled
library rpcrt4 UuidEqual UuidCompare RpcStringBindingParseW RpcStringFreeW RpcNetworkIsProtseqValidW
library ole32 CoTreatAsClass CoGetTreatAsClass HWND_UserSize HWND_UserMarshal HWND_UserUnmarshal
library netapi32 DsGetSiteNameW
library winmm waveInOpen mciSendStringW
library wscapi WscGetSecurityProviderHealth
library ntdsapi DsClientMakeSpnForTargetServerW
library davclnt DavInvalidateCache
library srpapi SrpGetEnterpriseIds
library virtdisk GetStorageDependencyInformation
library ninput CreateInteractionContext
library mfsensorgroup MFCreateSensorActivityMonitor
library mscms GetStandardColorSpaceProfileW
library credui CredUIPromptForWindowsCredentialsW
library msdmo MoInitMediaType MoFreeMediaType
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_small_requests.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$1" \
    "$work/test.obj" "$work"/*.lib
