#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-com-remote.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # machine target arch out
    local libs=()
    while read -r dll names; do
        [[ $1 == x64 ]] && names=$(sed 's/@[0-9]*//g' <<<"$names")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $names >"$work/$dll.def"
        llvm-dlltool -m "$3" -k -d "$work/$dll.def" -l "$work/$dll.lib"
        libs+=("$work/$dll.lib")
    done <<'L'
kernel32 GetLastError@0 ExitProcess@4 GetModuleFileNameW@12 GetCommandLineW@0 CreateEventW@16 SetEvent@4 ResetEvent@4 CloseHandle@4 CreateProcessW@40 WaitForSingleObject@8
user32 MsgWaitForMultipleObjects@20 PeekMessageW@20 DispatchMessageW@4
advapi32 OpenThreadToken@16 DuplicateTokenEx@24 RegCreateKeyExW@36 RegSetValueExW@24 RegCloseKey@4
ole32 CoTaskMemAlloc@4 CoTaskMemFree@4 CoInitializeEx@8 CoUninitialize@0 CoRegisterPSClsid@8 CoRegisterClassObject@20 CoRevokeClassObject@4 CoCreateInstance@20 CoGetClassObject@20 CoSetProxyBlanket@32 CoQueryProxyBlanket@32 CoImpersonateClient@0 CoRevertToSelf@0 CoGetCallContext@8
oleaut32 SysAllocString@4 SysFreeString@4 SysStringLen@4 VariantClear@4 BSTR_UserSize@12 BSTR_UserMarshal@12 BSTR_UserUnmarshal@12 BSTR_UserFree@8 VARIANT_UserSize@12 VARIANT_UserMarshal@12 VARIANT_UserUnmarshal@12 VARIANT_UserFree@8
rpcrt4 NdrDllGetClassObject@24 NdrDllCanUnloadNow@4 NdrCStdStubBuffer_Release@8 NdrCStdStubBuffer2_Release@8 NdrStubForwardingFunction@16 NdrStubCall2@16
L
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_com_remote.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$4" \
        "$work/test.obj" "${libs[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
